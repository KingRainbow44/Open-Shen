use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{PlayerSetPauseReq, PlayerSetPauseRsp, PlayerTimeNotify};
use open_shen_types::UnixMillis;

use super::props::{PlayerProp, PropNotify, write_prop};
use crate::event::{PlayerEventKind, emit_player};
use crate::team::facts::WorldFacts;

/// When the player first logged in; set once, never changed.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub at: UnixMillis,
}

/// Official `last_login_time_` and `cur_login_time_`; both 0 before the first login.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoginTimes {
    pub last: UnixMillis,
    pub cur: UnixMillis,
}

/// Official `pivot_client_time_`, `pivot_unix_time_`, `client_total_tick_time_`; all saved.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct TickPivot {
    pub client_secs: f64,
    pub unix_secs: f64,
    /// Sent back in `PlayerLoginRsp.total_tick_time`, so the client counts on from it.
    pub total_tick_secs: f64,
}

/// Runtime only: the client's last `PlayerSetPauseReq`, held until co-op allows it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct PauseRequest(ClockState);

/// What new-player schedules count from.
pub fn register_time(world: &World, player: Entity) -> UnixMillis {
    world
        .get::<Registration>(player)
        .map_or(UnixMillis::default(), |registration| registration.at)
}

/// Official `onFirstLogin` also locks game time and weather; quest execs unlock them later.
pub(crate) fn on_first_login(world: &mut World, player: Entity) {
    let at = world.resource::<WallClock>().now();
    world.entity_mut(player).insert(Registration { at });

    for lock in [PlayerProp::IsGameTimeLocked, PlayerProp::IsWeatherLocked] {
        write_prop(world, player, lock, 1, PropNotify::Silent);
    }
}

/// Official `onLogin`: the previous login becomes the last one, unless there was none.
pub(crate) fn stamp_login(world: &mut World, player: Entity) {
    let now = world.resource::<WallClock>().now();
    let mut times = world.get::<LoginTimes>(player).copied().unwrap_or_default();
    if times.cur != UnixMillis::default() {
        times.last = times.cur;
    }
    times.cur = now;
    world.entity_mut(player).insert(times);

    let kind = PlayerEventKind::LoggedIn {
        last: times.last,
        now,
    };
    emit_player(world, player, kind);
}

/// The official `setIsPaused`: always accepted, but the clock stops only out of co-op.
pub fn set_paused(world: &mut World, player: Entity, state: ClockState) {
    world.entity_mut(player).insert(PauseRequest(state));
    follow_request(world, player);
}

/// React schedule, on `Changed<WorldFacts>`: a second player arriving resumes a paused clock.
pub(crate) fn follow_world_facts(
    world: &mut World,
    players: &mut QueryState<Entity, Changed<WorldFacts>>,
) {
    let changed: Vec<Entity> = players.iter(world).collect();
    for player in changed {
        follow_request(world, player);
    }
}

/// Official `isPaused`: never paused in co-op, else as the client last asked.
fn follow_request(world: &mut World, player: Entity) {
    let requested = world
        .get::<PauseRequest>(player)
        .map_or(ClockState::Running, |request| request.0);
    let wanted = if WorldFacts::of(world, player).in_mp() {
        ClockState::Running
    } else {
        requested
    };
    let now = world.resource::<WallClock>().now();
    let Some(mut clock) = world.get_mut::<PausableClock>(player) else {
        return;
    };
    if clock.state() == wanted {
        return;
    }
    match wanted {
        ClockState::Paused => clock.pause(now),
        ClockState::Running => clock.resume(now),
    }
    let player_time = clock.now_ms();
    emit_player(
        world,
        player,
        PlayerEventKind::PauseChanged { state: wanted },
    );
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    let notify = PlayerTimeNotify {
        is_paused: wanted == ClockState::Paused,
        player_time,
        server_time: now.0,
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

pub(crate) fn on_set_pause(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PlayerSetPauseReq,
) -> PlayerSetPauseRsp {
    let state = if req.is_paused {
        ClockState::Paused
    } else {
        ClockState::Running
    };
    set_paused(world, ctx.player, state);
    PlayerSetPauseRsp::default()
}

#[cfg(test)]
mod tests {
    use open_shen_proto::MessageKind;

    use super::*;
    use crate::basic::props::prop;
    use crate::basic::testing::{Harness, NOW};

    fn clock_state(harness: &Harness) -> ClockState {
        harness
            .world
            .get::<PausableClock>(harness.player)
            .unwrap()
            .state()
    }

    fn pause_changes(harness: &Harness) -> Vec<ClockState> {
        harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::PauseChanged { state } => Some(state),
                _ => None,
            })
            .collect()
    }

    fn time_notifies(harness: &mut Harness) -> Vec<PlayerTimeNotify> {
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerTimeNotify)
            .map(|packet| PlayerTimeNotify::try_from(packet).unwrap())
            .collect()
    }

    fn pause_req(harness: &mut Harness, is_paused: bool) -> PlayerSetPauseRsp {
        let ctx = harness.ctx();
        let req = PlayerSetPauseReq {
            is_paused,
            ..Default::default()
        };
        let rsp = on_set_pause(&mut harness.world, &ctx, req);
        harness.settle();
        rsp
    }

    fn logins(harness: &Harness) -> Vec<(UnixMillis, UnixMillis)> {
        harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::LoggedIn { last, now } => Some((last, now)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_login_keeps_the_one_before_as_the_last_and_tells_the_watchers() {
        let mut harness = Harness::spawned();
        harness.login();
        let later = NOW.saturating_add(std::time::Duration::from_secs(3_600));
        harness.set_now(later);
        harness.login();

        let times = harness.world.get::<LoginTimes>(harness.player).copied();
        assert_eq!(
            times,
            Some(LoginTimes {
                last: NOW,
                cur: later
            })
        );
        assert_eq!(logins(&harness), [(UnixMillis(0), NOW), (NOW, later)]);
    }

    #[test]
    fn register_time_is_set_on_first_login_and_kept_on_later_logins() {
        let mut harness = Harness::spawned();
        assert_eq!(register_time(&harness.world, harness.player), NOW);

        let envelope = harness.snapshot();
        let later = NOW.saturating_add(std::time::Duration::from_secs(86_400 * 3));
        let harness = Harness::restored(&envelope, later, false);
        assert_eq!(register_time(&harness.world, harness.player), NOW);
    }

    #[test]
    fn a_first_login_starts_with_game_time_and_weather_locked() {
        let harness = Harness::spawned();
        let locked = |key| prop(&harness.world, harness.player, key);

        assert_eq!(locked(PlayerProp::IsGameTimeLocked), 1);
        assert_eq!(locked(PlayerProp::IsWeatherLocked), 1);
    }

    #[test]
    fn pausing_alone_stops_the_player_clock_and_tells_the_scene() {
        let mut harness = Harness::spawned();
        let rsp = pause_req(&mut harness, true);
        assert_eq!(rsp.retcode, 0);
        assert_eq!(clock_state(&harness), ClockState::Paused);
        assert_eq!(pause_changes(&harness), [ClockState::Paused]);
        let notifies = time_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert!(notifies[0].is_paused);
        assert_eq!(notifies[0].server_time, NOW.0);

        pause_req(&mut harness, false);
        assert_eq!(clock_state(&harness), ClockState::Running);
        assert_eq!(
            pause_changes(&harness),
            [ClockState::Paused, ClockState::Running]
        );
        assert!(!time_notifies(&mut harness)[0].is_paused);
    }

    #[test]
    fn a_pause_in_co_op_is_accepted_and_ignored() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldFacts {
            players: 2,
            ..Default::default()
        });
        harness.settle();
        let rsp = pause_req(&mut harness, true);
        assert_eq!(rsp.retcode, 0);
        assert_eq!(clock_state(&harness), ClockState::Running);
        assert!(pause_changes(&harness).is_empty());
        assert!(time_notifies(&mut harness).is_empty());
    }

    #[test]
    fn a_second_player_arriving_resumes_a_paused_clock() {
        let mut harness = Harness::spawned();
        pause_req(&mut harness, true);
        harness.sent();
        let player = harness.player;
        harness.world.entity_mut(player).insert(WorldFacts {
            players: 2,
            ..Default::default()
        });
        harness.settle();
        assert_eq!(clock_state(&harness), ClockState::Running);
        assert_eq!(
            pause_changes(&harness),
            [ClockState::Paused, ClockState::Running]
        );
        let notifies = time_notifies(&mut harness);
        assert_eq!(notifies.len(), 1);
        assert!(!notifies[0].is_paused);
    }
}
