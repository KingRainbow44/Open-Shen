use std::collections::BTreeMap;
use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ClientLockGameTimeNotify, PlayerPropNotify, PlayerSetPauseReq, PlayerSetPauseRsp,
    PlayerTimeNotify, ServerTimeNotify,
};
use open_shen_types::UnixMillis;
use tracing::warn;

use super::props::{PlayerProp, PropNotify, prop, prop_value, write_prop};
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

/// Runtime only: the player's `PlayerTimeNotify` resend timer is running.
#[derive(Component)]
struct TimeResend;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameTimeLock {
    #[default]
    Free,
    Locked,
}

/// Runtime only: official `is_game_time_locked_by_client_`, set for 7.2 `lockGameTime` talks.
#[derive(Component, Clone, Copy, Debug, Default)]
struct ClientTimeLock(GameTimeLock);

/// Official `PausableTimerMgr::update`: a game clock timer, so a paused clock resends nothing.
const TIME_RESEND_EVERY: Duration = Duration::from_secs(10);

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
    // Never back, or the later day a rewind left in `cur` counts again once real time gets there.
    times.cur = times.cur.max(now);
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
    let notify = time_notify(&clock, now);
    emit_player(
        world,
        player,
        PlayerEventKind::PauseChanged { state: wanted },
    );
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), notify);
}

/// Official `notifyPlayerTime`.
fn time_notify(clock: &PausableClock, now: UnixMillis) -> PlayerTimeNotify {
    PlayerTimeNotify {
        is_paused: clock.state() == ClockState::Paused,
        player_time: clock.now_ms(),
        server_time: now.0,
        ..Default::default()
    }
}

/// Official `PausableTimerMgr::start` at login; a relog keeps the timer already running.
pub(crate) fn start_time_resend(world: &mut World, player: Entity) {
    if world.get::<TimeResend>(player).is_some() {
        return;
    }

    let spec = TimerSpec {
        clock: Clock::Game(player),
        delay: TIME_RESEND_EVERY,
        repeat: Repeat::Every(TIME_RESEND_EVERY),
        owner: player,
        callback: resend_time,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(_) => {
            world.entity_mut(player).insert(TimeResend);
        }
        Err(error) => warn!("player time resend of {player} not started: {error}"),
    }
}

fn resend_time(world: &mut World, fired: Fired) {
    let now = world.resource::<WallClock>().now();
    let (Some(uid), Some(clock)) = (
        world.get::<PlayerUid>(fired.owner),
        world.get::<PausableClock>(fired.owner),
    ) else {
        return;
    };
    let notify = time_notify(clock, now);

    send(world, Recipient::Player(uid.0), notify);
}

/// Login's time notifies again, so client countdowns follow the moved clock without a relog.
pub(crate) fn on_clock_shifted(world: &mut World, _: &WallClockShifted) {
    let now = world.resource::<WallClock>().now();
    let mut players = world.query::<(&PlayerUid, &PausableClock)>();
    let notifies: Vec<_> = players
        .iter(world)
        .map(|(uid, clock)| (uid.0, time_notify(clock, now)))
        .collect();

    for (uid, notify) in notifies {
        let server_time = ServerTimeNotify {
            server_time: now.0,
            ..Default::default()
        };
        send(world, Recipient::Player(uid), server_time);
        send(world, Recipient::Player(uid), notify);
    }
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

/// Official `getIsGameTimeLocked`, the `IS_GAME_TIME_LOCKED` shown: quest lock or client lock.
pub fn is_game_time_locked(world: &World, player: Entity) -> bool {
    let client = world
        .get::<ClientTimeLock>(player)
        .copied()
        .unwrap_or_default();
    prop(world, player, PlayerProp::IsGameTimeLocked) != 0 || client.0 == GameTimeLock::Locked
}

/// Official `setIsGameTimeLocked`: saves the quest lock, sends the prop only on a combined change.
pub fn set_game_time_locked(world: &mut World, player: Entity, lock: GameTimeLock) {
    let before = is_game_time_locked(world, player);
    let value = i64::from(lock == GameTimeLock::Locked);

    write_prop(
        world,
        player,
        PlayerProp::IsGameTimeLocked,
        value,
        PropNotify::Silent,
    );
    notify_lock_change(world, player, before);
}

/// Official `onClientLockGameTimeNotify`; an empty body is `is_lock` false.
pub(crate) fn on_client_lock_game_time(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: ClientLockGameTimeNotify,
) {
    let lock = if notify.is_lock {
        GameTimeLock::Locked
    } else {
        GameTimeLock::Free
    };
    let held = world
        .get::<ClientTimeLock>(ctx.player)
        .copied()
        .unwrap_or_default();
    if held.0 == lock {
        return;
    }

    let before = is_game_time_locked(world, ctx.player);
    world.entity_mut(ctx.player).insert(ClientTimeLock(lock));
    notify_lock_change(world, ctx.player, before);

    let kind = PlayerEventKind::ClientTimeLockChanged { lock };
    emit_player(world, ctx.player, kind);
}

/// Official `onLogin` drops the client's lock unsent; the login burst carries the quest lock.
pub(crate) fn clear_client_lock(world: &mut World, player: Entity) {
    let held = world
        .get::<ClientTimeLock>(player)
        .copied()
        .unwrap_or_default();
    if held.0 == GameTimeLock::Free {
        return;
    }

    world
        .entity_mut(player)
        .insert(ClientTimeLock(GameTimeLock::Free));
    let kind = PlayerEventKind::ClientTimeLockChanged {
        lock: GameTimeLock::Free,
    };
    emit_player(world, player, kind);
}

/// Official `setGameTimeRunnable`: one `PlayerPropNotify`, only when the combined lock moved.
fn notify_lock_change(world: &mut World, player: Entity, before: bool) {
    let after = is_game_time_locked(world, player);
    if after == before {
        return;
    }
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let lock = PlayerProp::IsGameTimeLocked;
    let notify = PlayerPropNotify {
        prop_map: BTreeMap::from([(lock.id(), prop_value(lock, i64::from(after)))]),
        ..Default::default()
    };
    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use open_shen_proto::{MessageKind, Packet};
    use open_shen_types::Uid;

    use super::*;
    use crate::basic::testing::{Harness, NOW, UID};

    const GUEST: Uid = Uid(10_002);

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

    fn lock_notify(harness: &mut Harness, is_lock: bool) {
        let ctx = harness.ctx();
        let notify = ClientLockGameTimeNotify {
            is_lock,
            ..Default::default()
        };
        on_client_lock_game_time(&mut harness.world, &ctx, notify);
        harness.settle();
    }

    /// Each `IS_GAME_TIME_LOCKED` value sent since the last call.
    fn time_lock_props(harness: &mut Harness) -> Vec<i64> {
        let key = PlayerProp::IsGameTimeLocked.id();
        harness
            .sent()
            .into_iter()
            .filter(|packet| packet.kind() == MessageKind::PlayerPropNotify)
            .filter_map(|packet| {
                let notify = PlayerPropNotify::try_from(packet).unwrap();
                notify.prop_map.get(&key).map(|value| value.val)
            })
            .collect()
    }

    fn client_lock_changes(harness: &Harness) -> Vec<GameTimeLock> {
        harness
            .events()
            .into_iter()
            .filter_map(|kind| match kind {
                PlayerEventKind::ClientTimeLockChanged { lock } => Some(lock),
                _ => None,
            })
            .collect()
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
    fn a_login_at_a_rewound_clock_keeps_the_later_login_as_the_current_one() {
        let mut harness = Harness::spawned();
        let later = NOW.saturating_add(Duration::from_secs(86_400));
        harness.set_now(later);
        harness.login();

        rewind_wall_clock(&mut harness.world, NOW);
        harness.login();
        harness.set_now(later);
        harness.login();

        let expected = [(UnixMillis(0), later), (later, NOW), (later, later)];
        assert_eq!(logins(&harness), expected);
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
    fn the_client_lock_sends_the_prop_only_when_the_combined_lock_changes() {
        let mut harness = Harness::spawned();
        set_game_time_locked(&mut harness.world, harness.player, GameTimeLock::Free);
        assert_eq!(time_lock_props(&mut harness), [0]);

        lock_notify(&mut harness, true);
        lock_notify(&mut harness, true);
        assert_eq!(time_lock_props(&mut harness), [1]);
        lock_notify(&mut harness, false);
        assert_eq!(time_lock_props(&mut harness), [0]);
        let changes = [GameTimeLock::Locked, GameTimeLock::Free];
        assert_eq!(client_lock_changes(&harness), changes);

        set_game_time_locked(&mut harness.world, harness.player, GameTimeLock::Locked);
        lock_notify(&mut harness, true);
        lock_notify(&mut harness, false);
        assert_eq!(time_lock_props(&mut harness), [1]);
    }

    #[test]
    fn the_quest_lock_under_a_client_lock_sends_nothing_and_keeps_the_saved_prop() {
        let mut harness = Harness::spawned();
        lock_notify(&mut harness, true);
        set_game_time_locked(&mut harness.world, harness.player, GameTimeLock::Free);
        assert!(time_lock_props(&mut harness).is_empty());
        let saved = prop(&harness.world, harness.player, PlayerProp::IsGameTimeLocked);
        assert_eq!(saved, 0);
        assert!(is_game_time_locked(&harness.world, harness.player));

        lock_notify(&mut harness, false);
        assert_eq!(time_lock_props(&mut harness), [0]);
    }

    #[test]
    fn a_login_clears_the_client_lock_without_a_prop_notify() {
        let mut harness = Harness::spawned();
        set_game_time_locked(&mut harness.world, harness.player, GameTimeLock::Free);
        lock_notify(&mut harness, true);
        harness.sent();

        harness.login();
        assert!(!is_game_time_locked(&harness.world, harness.player));
        assert!(time_lock_props(&mut harness).is_empty());
        let changes = [GameTimeLock::Locked, GameTimeLock::Free];
        assert_eq!(client_lock_changes(&harness), changes);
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
    fn a_clock_shift_sends_every_player_the_time_notifies_of_a_login() {
        let mut harness = Harness::spawned();
        pause_req(&mut harness, true);
        let guest = harness
            .registry
            .restore_player(
                &mut harness.world,
                GUEST,
                &SaveEnvelope::default(),
                WorldRole::Guest,
            )
            .unwrap();
        harness.settle();
        harness.sent();

        let later = NOW.saturating_add(Duration::from_secs(3_600));
        harness.set_now(later);
        advance_clocks(&mut harness.world);
        let player_time = |player| {
            let clock = harness.world.get::<PausableClock>(player).unwrap();
            clock.now_ms()
        };
        let (paused_at, running_at) = (player_time(harness.player), player_time(guest));

        emit(&mut harness.world, WallClockShifted);
        harness.settle();
        let mut sent: BTreeMap<Uid, Vec<Packet>> = BTreeMap::new();
        for outbound in harness.world.resource_mut::<Outbox>().take() {
            let Recipient::Player(uid) = outbound.to else {
                panic!("a time notify went to {:?}", outbound.to);
            };
            sent.entry(uid).or_default().push(outbound.packet);
        }

        let server_time = ServerTimeNotify {
            server_time: later.0,
            ..Default::default()
        };
        let time = |is_paused, player_time| PlayerTimeNotify {
            is_paused,
            player_time,
            server_time: later.0,
            ..Default::default()
        };
        let owner = vec![server_time.clone().into(), time(true, paused_at).into()];
        let visitor = vec![server_time.into(), time(false, running_at).into()];
        assert_eq!(sent, BTreeMap::from([(UID, owner), (GUEST, visitor)]));
    }

    #[test]
    fn a_running_clock_resends_the_player_time_every_ten_seconds_and_a_paused_one_never() {
        let mut harness = Harness::spawned();
        harness.login();
        harness.login();
        harness.sent();
        let after = |harness: &mut Harness, secs| {
            let now = harness.world.resource::<WallClock>().now();
            harness.set_now(now.saturating_add(Duration::from_secs(secs)));
            advance_clocks(&mut harness.world);
            fire_due(&mut harness.world, &mut |_| {});
            harness.settle();
            time_notifies(harness)
        };

        let early = after(&mut harness, 9);
        let due = after(&mut harness, 1);
        pause_req(&mut harness, true);
        harness.sent();
        let paused = after(&mut harness, 60);

        assert!(early.is_empty());
        let player_time = harness.world.get::<PausableClock>(harness.player).unwrap();
        let expected = PlayerTimeNotify {
            is_paused: false,
            player_time: player_time.now_ms(),
            server_time: NOW.0 + 10_000,
            ..Default::default()
        };
        assert_eq!(due, [expected]);
        assert!(paused.is_empty());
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
