//! Cross-seam event subscriptions: world events reaching the game, player events the world.

use open_shen_ecs::prelude::{Registrar, World};
use open_shen_player_core::event::{PlayerEvent, PlayerEventKind};
use open_shen_types::CloseReason;
use open_shen_world_combat::stamina::set_limit;
use open_shen_world_gadget::rescale_monsters;
use open_shen_world_scene::events::{SpeedKick, TransferGuardKick, WorldFullKick};
use open_shen_world_scene::time::set_paused;

use crate::coop::{PlayerJoinedWorld, PlayerLeftWorld, kick_by_play};
use crate::runtime::defer;
use crate::save::{LeaveReason, leave_world};

pub(super) fn register(r: &mut Registrar) {
    r.on_event(speed_kick);
    r.on_event(world_full_kick);
    r.on_event(transfer_guard_kick);
    r.on_event(player_event);
}

pub(super) fn register_gadget(r: &mut Registrar) {
    r.on_event(player_joined_world);
    r.on_event(player_left_world);
}

/// Official `disconnectSession(13)`, unheld: a held entity would keep its world-scene kick mark.
fn speed_kick(world: &mut World, event: &SpeedKick) {
    let uid = event.uid;
    defer(world, move |cx| {
        leave_world(cx, uid, LeaveReason::Kick(CloseReason::CheckMoveSpeed));
    });
}

fn world_full_kick(world: &mut World, event: &WorldFullKick) {
    let uid = event.uid;
    defer(world, move |cx| {
        leave_world(cx, uid, LeaveReason::Kick(CloseReason::ServerKick));
    });
}

fn transfer_guard_kick(world: &mut World, event: &TransferGuardKick) {
    kick_by_play(world, event.uid);
}

fn player_event(world: &mut World, event: &PlayerEvent) {
    match event.kind {
        PlayerEventKind::PauseChanged { state } => set_paused(world, event.uid, state),
        PlayerEventKind::StaminaLimitChanged { limit } => set_limit(world, event.player, limit),
        _ => {}
    }
}

fn player_joined_world(world: &mut World, _: &PlayerJoinedWorld) {
    rescale_monsters(world);
}

/// Official skips the owner's own leave; 033 raises `PlayerLeftWorld` for guests only.
fn player_left_world(world: &mut World, _: &PlayerLeftWorld) {
    rescale_monsters(world);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::*;
    use open_shen_types::{Uid, UnixMillis};
    use open_shen_world_scene::world::WorldState;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::runtime::testing::{Harness, LEVEL, test_pack};

    const UID: Uid = Uid(10001);

    fn registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        registrar.finish().unwrap()
    }

    /// The close reason, and whether the world still holds the player afterwards.
    async fn kicked_with(event: impl Event + Clone) -> (CloseReason, bool) {
        let mut harness = Harness::new(registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, UID.0).await;
        let world = harness.world(UID.0);
        world.run(move |cx| emit(cx.world, event)).await.unwrap();
        let reason = harness.gate.closed(7).await;
        let held = world
            .run(|cx| cx.world.resource::<PlayerIndex>().get(UID).is_some())
            .await
            .unwrap();
        (reason, held)
    }

    #[tokio::test(start_paused = true)]
    async fn a_speed_kick_closes_the_session_and_holds_nothing_for_reconnect() {
        let kicked = kicked_with(SpeedKick { uid: UID }).await;
        assert_eq!(kicked, (CloseReason::CheckMoveSpeed, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_world_full_kick_closes_the_session_with_server_kick() {
        let kicked = kicked_with(WorldFullKick { uid: UID }).await;
        assert_eq!(kicked, (CloseReason::ServerKick, false));
    }

    #[tokio::test(start_paused = true)]
    async fn a_route_for_a_player_outside_this_world_does_nothing() {
        let mut harness = Harness::new(registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, UID.0).await;
        let world = harness.world(UID.0);
        let stranger = Uid(20);
        world
            .run(move |cx| {
                emit(cx.world, SpeedKick { uid: stranger });
                emit(cx.world, WorldFullKick { uid: stranger });
            })
            .await
            .unwrap();
        assert!(world.run(|cx| cx.is_attached(UID)).await.unwrap());
    }

    fn kick_on_spawn(world: &mut World, player: Entity) {
        let uid = world.get::<PlayerUid>(player).unwrap().0;
        emit(world, WorldFullKick { uid });
    }

    const FULL_WORLD: Plugin = Plugin {
        name: "full-world",
        api: 1,
        build: |r| r.on_player(PlayerPhase::Spawned, kick_on_spawn),
    };

    #[tokio::test(start_paused = true)]
    async fn a_world_full_kick_from_the_spawn_hook_closes_the_entering_session() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(FULL_WORLD);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let mut harness =
            Harness::new(registrar.finish().unwrap(), LoginSaveConfig::default()).await;
        harness.start_login(7, UID.0);
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
    }

    #[test]
    fn pause_changed_reaches_the_world_clock() {
        let registry = Arc::new(registry());
        let init = WorldInit {
            owner: UID,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(test_pack()),
            now: UnixMillis(1_000_000),
        };
        let mut parts = registry.new_world(&init, &|_| {});
        let paused = PlayerEvent {
            uid: UID,
            player: parts.world.spawn_empty().id(),
            kind: PlayerEventKind::PauseChanged {
                state: ClockState::Paused,
            },
        };
        emit(&mut parts.world, paused);
        let limits = SettleLimits::default();
        settle(
            &mut parts.world,
            registry.routes(),
            &mut parts.react,
            limits,
        );
        let state = parts.world.resource::<WorldState>().owner_pause;
        assert_eq!(state, ClockState::Paused);
    }
}
