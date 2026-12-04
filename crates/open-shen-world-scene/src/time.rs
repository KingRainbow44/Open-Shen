use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ChangeGameTimeReq, ChangeGameTimeRsp, ClientSetGameTimeReq, ClientSetGameTimeRsp,
    PlayerGameTimeByLuaNotify, PlayerGameTimeNotify, SceneTimeNotify,
};
use open_shen_resources::ConstValues;
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use crate::enter::ScenePresence;
use crate::error::SceneError;
use crate::events::{GameHourPassed, GameTimeChanged};
use crate::forecast::refresh_weather_on_time;
use crate::scene::{SceneRoot, players_in_scene};
use crate::weather::WeatherLock;
use crate::world::{OwnedWorld, WorldMode, WorldState, owned_world, owned_world_mut};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeLock {
    #[default]
    Running,
    Locked,
}

pub const MINUTES_PER_DAY: u32 = 1440;

/// One game minute per real second (AstaPS's `World.getTotalGameTimeMinutes`).
pub(crate) const GAME_MS_PER_MINUTE: u64 = 1000;

pub(crate) const TIME_SYNC_PERIOD: Duration = Duration::from_secs(10);

/// Total game minutes since the world began; `% MINUTES_PER_DAY` for the time of day.
pub fn game_minutes(world: &World) -> u64 {
    game_clock(world).now_ms() / GAME_MS_PER_MINUTE
}

/// Official `setGameTime`: a locked clock is left alone, and that still counts as success.
pub fn set_game_time(world: &mut World, minute_of_day: u32, extra_days: u32) {
    if game_lock(world) == TimeLock::Locked {
        debug!("game time is locked, {minute_of_day} plus {extra_days} days ignored");
        return;
    }
    force_set_game_time(world, minute_of_day, extra_days);
}

/// Forward to `minute_of_day`, plus `extra_days`, never backwards, lock or not (official).
pub fn force_set_game_time(world: &mut World, minute_of_day: u32, extra_days: u32) {
    advance_clocks(world);
    let day = u64::from(MINUTES_PER_DAY);
    let current = game_minutes(world);
    let requested = u64::from(minute_of_day);
    let base = if current > requested {
        let (current_of_day, mut target) = (current % day, requested % day);
        if target < current_of_day {
            target += day;
        }
        current + target - current_of_day
    } else {
        requested
    };
    let minutes = base.saturating_add(u64::from(extra_days).saturating_mul(day));
    move_game_time(world, minutes);
    notify_game_time(world);
    refresh_weather_on_time(world);
}

/// Official GM `CHANGE_GAME_TIME`'s `forceSetGameTime`: refused to a guest; the new total minutes.
pub fn set_game_time_by_gm(
    world: &mut World,
    player: Entity,
    minute_of_day: u32,
) -> Result<u64, SceneError> {
    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .ok_or(SceneError::NotInScene(player))?;
    let scene_owner = world
        .get::<ScenePresence>(player)
        .and_then(|presence| world.get::<SceneRoot>(presence.scene))
        .map(|root| root.owner);
    // Official lets a player with no current scene through.
    if scene_owner.is_some_and(|owner| owner != uid) {
        return Err(SceneError::NotSceneOwner(uid));
    }

    force_set_game_time(world, minute_of_day, 0);

    Ok(game_minutes(world))
}

/// Official `SkipTeyvatTime`'s clock half: on by `minutes`, then the Lua notify to `scene`.
pub fn skip_game_time(
    world: &mut World,
    player: Entity,
    scene: Entity,
    minutes: u32,
    sim_speed: u32,
) -> Result<(), SceneError> {
    if minutes == 0 || minutes > MINUTES_PER_DAY {
        return Err(SceneError::GameTimeOutOfRange {
            game_time: minutes,
            extra_days: 0,
        });
    }
    let uid = world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .ok_or(SceneError::NotInScene(player))?;
    let scene_owner = world.get::<SceneRoot>(scene).map(|root| root.owner);
    if scene_owner != Some(uid) {
        return Err(SceneError::NotSceneOwner(uid));
    }

    advance_clocks(world);
    let minutes = game_minutes(world) + u64::from(minutes);
    move_game_time(world, minutes);

    let notify = PlayerGameTimeByLuaNotify {
        uid: uid.0,
        game_time: u32::try_from(minutes).unwrap_or(u32::MAX),
        sim_speed,
        ..PlayerGameTimeByLuaNotify::default()
    };
    for to in players_in_scene(world, scene) {
        send(world, Recipient::Player(to), notify.clone());
    }
    refresh_weather_on_time(world);

    Ok(())
}

/// Sets the clock to `minutes`, never back inside the current minute, and saves it.
fn move_game_time(world: &mut World, minutes: u64) {
    let game_ms = minutes
        .saturating_mul(GAME_MS_PER_MINUTE)
        .max(game_clock(world).now_ms());
    set_game_clock(world, game_ms);
    if let Some(mut owned) = owned_world_mut(world) {
        owned.game_ms = game_ms;
    }
    let owner = world.resource::<WorldState>().owner;
    emit(world, GameTimeChanged { owner, minutes });
}

/// The owner's `IS_GAME_TIME_LOCKED` mirror; unchanged or with the owner away it does nothing.
pub fn lock_game_time(world: &mut World, lock: TimeLock) {
    let Some(mut owned) = owned_world_mut(world) else {
        debug!("game time lock {lock:?} with the owner away, ignored");
        return;
    };
    if owned.game_lock == lock {
        return;
    }
    owned.game_lock = lock;
    sync_clocks(world);
    notify_game_time(world);
    notify_scene_time(world);
}

/// Runtime only: official `is_game_time_locked_by_client_`, held while a locking talk is open.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct ClientTimeLocked;

/// Official `setIsGameTimeLockedByClient`: the owner's stops the game clock in every mode.
pub fn set_client_lock(world: &mut World, player: Entity, lock: TimeLock) {
    let Ok(mut entity) = world.get_entity_mut(player) else {
        return;
    };
    match lock {
        TimeLock::Locked => {
            entity.insert(ClientTimeLocked);
        }
        TimeLock::Running => {
            entity.remove::<ClientTimeLocked>();
        }
    }

    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return;
    }

    let before = game_clock(world).state();
    sync_clocks(world);
    if before == ClockState::Paused && game_clock(world).state() == ClockState::Running {
        notify_game_time(world);
    }
}

/// Only the owner's counts; kept in multi mode and applied back in single (official `isPaused`).
pub fn set_paused(world: &mut World, uid: Uid, state: ClockState) {
    if uid != world.resource::<WorldState>().owner {
        debug!("pause {state:?} from {uid} ignored");
        return;
    }
    world.resource_mut::<WorldState>().owner_pause = state;
    sync_clocks(world);
    notify_game_time(world);
    notify_scene_time(world);
}

/// The game clock runs unless locked or paused; scene clocks run unless paused.
pub(crate) fn sync_clocks(world: &mut World) {
    advance_clocks(world);
    let now = world.resource::<WallClock>().now();
    let state = world.resource::<WorldState>();
    let paused = state.owner_pause == ClockState::Paused && state.mode == WorldMode::Single;
    let root = state.root;
    let game_runs = !paused && game_lock(world) == TimeLock::Running && !owner_client_locked(world);
    let mut clocks = world.query_filtered::<&mut PausableClock, With<SceneRoot>>();
    for mut clock in clocks.iter_mut(world) {
        set_running(&mut clock, !paused, now);
    }
    if let Some(mut clock) = world.get_mut::<PausableClock>(root) {
        set_running(&mut clock, game_runs, now);
    }
}

fn set_running(clock: &mut Mut<PausableClock>, running: bool, now: UnixMillis) {
    match (clock.state(), running) {
        (ClockState::Paused, true) => clock.resume(now),
        (ClockState::Running, false) => clock.pause(now),
        _ => {}
    }
}

/// Official `PlayerBasicComp` bound on `ChangeGameTimeReq.extra_days`.
const MAX_EXTRA_DAYS: u32 = 2;

/// Official `checkAndUpdateSetGameTimeCd`, which only logs a request inside it.
const SET_GAME_TIME_COOLDOWN_MS: u64 = 1000;

/// Wall ms of the player's last accepted `ChangeGameTimeReq`; runtime only.
#[derive(Component, Clone, Copy, Debug, Default)]
struct LastGameTimeSet(u64);

pub(crate) fn on_change_game_time(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChangeGameTimeReq,
) -> ChangeGameTimeRsp {
    if let Err(error) = check_change_game_time(world, ctx, &req) {
        debug!("game time change from {} refused: {error}", ctx.uid);
        return ChangeGameTimeRsp {
            retcode: error.retcode().0,
            ..ChangeGameTimeRsp::default()
        };
    }
    if req.is_force_set {
        force_set_game_time(world, req.game_time, req.extra_days);
    } else {
        set_game_time(world, req.game_time, req.extra_days);
    }
    // Official echoes the request, not the resulting minute.
    ChangeGameTimeRsp {
        retcode: Retcode::SUCC.0,
        cur_game_time: req.game_time,
        extra_days: req.extra_days,
        ..ChangeGameTimeRsp::default()
    }
}

/// The 7.2 wait-until clock; `game_time` is an absolute minute, not a minute of the day.
pub(crate) fn on_client_set_game_time(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ClientSetGameTimeReq,
) -> ClientSetGameTimeRsp {
    if let Err(error) = check_time_setter(world, ctx) {
        debug!("client game time set from {} refused: {error}", ctx.uid);
        return ClientSetGameTimeRsp {
            retcode: error.retcode().0,
            client_game_time: req.client_game_time,
            ..ClientSetGameTimeRsp::default()
        };
    }
    if req.is_force_set {
        force_set_game_time(world, req.game_time, 0);
    } else {
        set_game_time(world, req.game_time, 0);
    }
    ClientSetGameTimeRsp {
        retcode: Retcode::SUCC.0,
        client_game_time: req.client_game_time,
        game_time: req.game_time,
        ..ClientSetGameTimeRsp::default()
    }
}

/// Official order: range, cooldown, then the sender must own its current scene.
fn check_change_game_time(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &ChangeGameTimeReq,
) -> Result<(), SceneError> {
    if req.game_time > MINUTES_PER_DAY || req.extra_days > MAX_EXTRA_DAYS {
        return Err(SceneError::GameTimeOutOfRange {
            game_time: req.game_time,
            extra_days: req.extra_days,
        });
    }
    check_time_setter(world, ctx)
}

fn check_time_setter(world: &mut World, ctx: &HandlerCtx) -> Result<(), SceneError> {
    let now_ms = world.resource::<WallClock>().now().0;
    let last = world
        .get::<LastGameTimeSet>(ctx.player)
        .copied()
        .unwrap_or_default();
    if now_ms <= last.0 + SET_GAME_TIME_COOLDOWN_MS {
        debug!("{} changes the game time again within a second", ctx.uid);
    } else {
        world.entity_mut(ctx.player).insert(LastGameTimeSet(now_ms));
    }
    let scene_owner = world
        .get::<ScenePresence>(ctx.player)
        .and_then(|presence| world.get::<SceneRoot>(presence.scene))
        .map(|root| root.owner);
    if scene_owner != Some(ctx.uid) {
        return Err(SceneError::NotSceneOwner(ctx.uid));
    }
    Ok(())
}

/// Wall timer: `PlayerGameTimeNotify` to every player (AstaPS cadence).
pub(crate) fn sync_game_time(world: &mut World, _: Fired) {
    advance_clocks(world);
    notify_game_time(world);
}

/// The owner's saved game time and lock onto the world clock, once the owner is spawned.
pub(crate) fn restore_game_clock(world: &mut World) {
    let Some(game_ms) = owned_world(world).map(|owned| owned.game_ms) else {
        return;
    };
    set_game_clock(world, game_ms);
    sync_clocks(world);
}

const INIT_GAME_TIME: &str = "CONST_VALUE_INIT_GAME_TIME";

/// Official `PlayerBasicComp::onFirstLogin`: the init game time, with time and weather locked.
pub(crate) fn on_first_login(world: &mut World, player: Entity) {
    let owner = world.resource::<WorldState>().owner;
    if world.get::<PlayerUid>(player).map(|uid| uid.0) != Some(owner) {
        return;
    }
    let data = world.resource::<GameData>().0.clone();
    let minutes = init_game_minutes(&data.item().const_values);

    let mut entity = world.entity_mut(player);
    let mut owned = entity.entry::<OwnedWorld>().or_default().into_mut();
    owned.game_ms = u64::from(minutes) * GAME_MS_PER_MINUTE;
    owned.game_lock = TimeLock::Locked;
    owned.weather_lock = WeatherLock::Locked;
    restore_game_clock(world);
}

/// `(int)(hours * 60)`, as official; 0 for a pack without the row.
fn init_game_minutes(consts: &ConstValues) -> u32 {
    let hours = consts
        .get(INIT_GAME_TIME)
        .and_then(|slots| slots.first()?.parse::<f32>().ok());
    hours.map_or(0, |hours| (hours * 60.0) as u32)
}

const GAME_HOUR_MS: u64 = 60 * GAME_MS_PER_MINUTE;

#[derive(Resource, Default)]
struct GameHourTimer(Option<TimerId>);

/// Game-clock timer at each in-game hour boundary (official `World::onGameHourChange`).
pub(crate) fn schedule_game_hour(world: &mut World) {
    advance_clocks(world);
    let root = world.resource::<WorldState>().root;
    let into_hour = game_clock(world).now_ms() % GAME_HOUR_MS;
    let spec = TimerSpec {
        clock: Clock::Game(root),
        delay: Duration::from_millis(GAME_HOUR_MS - into_hour),
        repeat: Repeat::Once,
        owner: root,
        callback: on_game_hour,
        payload: 0,
    };
    let id = schedule(world, spec).expect("the world root carries the game clock");
    let previous = world.get_resource_or_init::<GameHourTimer>().0.replace(id);
    if let Some(previous) = previous {
        cancel(world, previous);
    }
}

fn on_game_hour(world: &mut World, _: Fired) {
    advance_clocks(world);
    let game_ms = game_clock(world).now_ms();
    // The running clock never dirties the save on its own.
    if let Some(mut owned) = owned_world_mut(world) {
        owned.game_ms = game_ms;
    }
    let hours = game_minutes(world) / 60;
    let hour = u32::try_from(hours % 24).expect("an hour of the day fits u32");
    let owner = world.resource::<WorldState>().owner;
    emit(world, GameHourPassed { owner, hour });
    schedule_game_hour(world);
    refresh_weather_on_time(world);
}

/// Replaces the root's clock, keeping its run state, and moves the hour timer to match.
fn set_game_clock(world: &mut World, game_ms: u64) {
    advance_clocks(world);
    let now = world.resource::<WallClock>().now();
    let root = world.resource::<WorldState>().root;
    let mut clock = PausableClock::new(game_ms, now);
    if game_clock(world).state() == ClockState::Paused {
        clock.pause(now);
    }
    world.entity_mut(root).insert(clock);
    schedule_game_hour(world);
}

fn game_clock(world: &World) -> PausableClock {
    let root = world.resource::<WorldState>().root;
    *world
        .get::<PausableClock>(root)
        .expect("the world root carries the game clock")
}

fn game_lock(world: &World) -> TimeLock {
    owned_world(world).map_or(TimeLock::Running, |owned| owned.game_lock)
}

fn owner_client_locked(world: &World) -> bool {
    let owner = world.resource::<WorldState>().owner;
    let player = world.resource::<PlayerIndex>().get(owner);
    player.is_some_and(|player| world.get::<ClientTimeLocked>(player).is_some())
}

/// Carries the world owner's uid for every receiver, as official `notifyGameTime`.
pub(crate) fn game_time_notify(world: &World) -> PlayerGameTimeNotify {
    PlayerGameTimeNotify {
        is_home: world.resource::<WorldOwner>().kind == WorldKind::Home,
        uid: world.resource::<WorldState>().owner.0,
        game_time: u32::try_from(game_minutes(world)).unwrap_or(u32::MAX),
        ..PlayerGameTimeNotify::default()
    }
}

fn notify_game_time(world: &mut World) {
    let uids: Vec<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    for uid in uids {
        let notify = game_time_notify(world);
        send(world, Recipient::Player(uid), notify);
    }
}

pub(crate) fn scene_time_notify(world: &World, scene: Entity) -> Option<SceneTimeNotify> {
    let clock = world.get::<PausableClock>(scene)?;
    let scene_id = world.get::<SceneRoot>(scene)?.id;
    Some(SceneTimeNotify {
        is_paused: clock.state() == ClockState::Paused,
        scene_id: scene_id.0,
        scene_time: clock.now_ms(),
        ..SceneTimeNotify::default()
    })
}

fn notify_scene_time(world: &mut World) {
    let mut present = world.query::<(&PlayerUid, &ScenePresence)>();
    let mut present: Vec<(Uid, ScenePresence)> = present
        .iter(world)
        .map(|(uid, presence)| (uid.0, *presence))
        .collect();
    present.sort_by_key(|(uid, _)| *uid);
    for (uid, presence) in present {
        let Some(notify) = scene_time_notify(world, presence.scene) else {
            continue;
        };
        send(world, Recipient::Player(uid), notify);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::ConstValueRow;

    use super::*;
    use crate::testing;
    use crate::world::{OwnedWorld, set_mode};

    fn advance(world: &mut World, ms: u64) {
        let now = world.resource::<WallClock>().now().0;
        world.resource_mut::<WallClock>().set(UnixMillis(now + ms));
        advance_clocks(world);
        fire_due(world, &mut |_| {});
    }

    #[test]
    fn game_time_advances_one_minute_per_second() {
        let mut harness = testing::harness();
        let start = game_minutes(&harness.world);
        advance(&mut harness.world, 90_000);
        assert_eq!(game_minutes(&harness.world), start + 90);
    }

    #[test]
    fn a_locked_game_time_does_not_advance() {
        let mut harness = testing::harness();
        let start = game_minutes(&harness.world);
        lock_game_time(&mut harness.world, TimeLock::Locked);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start);
        set_game_time(&mut harness.world, 600, 0);
        assert_eq!(game_minutes(&harness.world), start);
        force_set_game_time(&mut harness.world, 600, 0);
        assert_eq!(game_minutes(&harness.world), 600);

        lock_game_time(&mut harness.world, TimeLock::Running);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), 600 + 60);
    }

    #[test]
    fn the_owners_client_lock_stops_the_game_clock_until_released() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        set_mode(&mut harness.world, WorldMode::Multi);
        let start = game_minutes(&harness.world);
        set_client_lock(&mut harness.world, owner, TimeLock::Locked);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start);
        harness.sent::<PlayerGameTimeNotify>();

        set_client_lock(&mut harness.world, owner, TimeLock::Running);
        assert_eq!(harness.sent::<PlayerGameTimeNotify>().len(), 1);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 60);
    }

    #[test]
    fn a_client_lock_refuses_no_time_change() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        set_client_lock(&mut harness.world, owner, TimeLock::Locked);
        set_game_time(&mut harness.world, 600, 0);
        assert_eq!(
            game_minutes(&harness.world) % u64::from(MINUTES_PER_DAY),
            600
        );
    }

    #[test]
    fn a_guests_client_lock_leaves_the_world_clock_running() {
        let mut harness = testing::harness();
        let guest = harness.add_player(Uid(20));
        let start = game_minutes(&harness.world);
        set_client_lock(&mut harness.world, guest, TimeLock::Locked);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 60);
    }

    #[test]
    fn a_guest_pause_does_not_pause_the_world() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.add_player(Uid(20));
        let start = game_minutes(&harness.world);
        set_paused(&mut harness.world, Uid(20), ClockState::Paused);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 60);

        set_paused(&mut harness.world, harness.owner, ClockState::Paused);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 60);
        let scene_clock = *harness.world.get::<PausableClock>(scene).unwrap();
        assert_eq!(scene_clock.state(), ClockState::Paused);

        set_mode(&mut harness.world, WorldMode::Multi);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 120);
    }

    #[test]
    fn an_owner_pause_sent_in_multi_mode_counts_back_in_single_mode() {
        let mut harness = testing::harness();
        harness.big_world();
        let start = game_minutes(&harness.world);
        set_paused(&mut harness.world, harness.owner, ClockState::Paused);
        set_mode(&mut harness.world, WorldMode::Multi);
        set_paused(&mut harness.world, harness.owner, ClockState::Running);
        set_mode(&mut harness.world, WorldMode::Single);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 60);

        set_mode(&mut harness.world, WorldMode::Multi);
        set_paused(&mut harness.world, harness.owner, ClockState::Paused);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 120);
        set_mode(&mut harness.world, WorldMode::Single);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), start + 120);
    }

    #[test]
    fn set_game_time_never_moves_backwards() {
        let mut harness = testing::harness();
        advance(&mut harness.world, 600_000);
        assert_eq!(
            game_minutes(&harness.world) % u64::from(MINUTES_PER_DAY),
            600
        );
        harness.sent::<PlayerGameTimeNotify>();

        set_game_time(&mut harness.world, 540, 0);
        assert_eq!(game_minutes(&harness.world), 1440 + 540);
        set_game_time(&mut harness.world, 600, 2);
        assert_eq!(game_minutes(&harness.world), 3 * 1440 + 600);
        let owned = crate::world::owned_world(&harness.world).unwrap();
        assert_eq!(owned.game_ms, (3 * 1440 + 600) * GAME_MS_PER_MINUTE);
        let sent = harness.sent::<PlayerGameTimeNotify>();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].1.game_time, 3 * 1440 + 600);
        assert_eq!(sent[1].1.uid, 1);
        harness.settle();
        assert_eq!(harness.events::<GameTimeChanged>().len(), 2);
    }

    #[test]
    fn a_guest_receives_the_game_time_with_the_owners_uid() {
        let mut harness = testing::harness();
        harness.add_player(Uid(20));
        harness.sent::<PlayerGameTimeNotify>();

        set_game_time(&mut harness.world, 600, 0);
        advance(&mut harness.world, TIME_SYNC_PERIOD.as_millis() as u64);
        let sent = harness.sent::<PlayerGameTimeNotify>();
        let to_guest: Vec<u32> = sent
            .iter()
            .filter(|(to, _)| *to == Recipient::Player(Uid(20)))
            .map(|(_, notify)| notify.uid)
            .collect();
        assert_eq!(to_guest, [testing::OWNER.0, testing::OWNER.0]);
        assert!(
            sent.iter()
                .all(|(_, notify)| notify.uid == testing::OWNER.0)
        );
    }

    #[test]
    fn setting_the_current_minute_keeps_the_seconds_already_run() {
        let mut harness = testing::harness();
        advance(&mut harness.world, 600_900);
        set_game_time(&mut harness.world, 600, 0);
        assert_eq!(game_clock(&harness.world).now_ms(), 600_900);
    }

    #[test]
    fn each_game_hour_writes_the_clock_into_the_owned_world() {
        let mut harness = testing::harness();
        advance(&mut harness.world, 59_000);
        assert_eq!(
            crate::world::owned_world(&harness.world).unwrap().game_ms,
            0
        );
        advance(&mut harness.world, 1_000);
        let owned = crate::world::owned_world(&harness.world).unwrap();
        assert_eq!(owned.game_ms, GAME_HOUR_MS);
    }

    fn change(harness: &mut testing::Harness, uid: Uid, game_time: u32, extra_days: u32) -> i32 {
        let req = ChangeGameTimeReq {
            game_time,
            extra_days,
            ..ChangeGameTimeReq::default()
        };
        change_rsp(harness, uid, req).retcode
    }

    fn change_rsp(
        harness: &mut testing::Harness,
        uid: Uid,
        req: ChangeGameTimeReq,
    ) -> ChangeGameTimeRsp {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        on_change_game_time(&mut harness.world, &ctx, req)
    }

    fn client_set(
        harness: &mut testing::Harness,
        uid: Uid,
        game_time: u32,
    ) -> ClientSetGameTimeRsp {
        let ctx = HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: open_shen_types::ClientSeq(1),
            sent_ms: None,
        };
        let req = ClientSetGameTimeReq {
            client_game_time: 7,
            game_time,
            ..ClientSetGameTimeReq::default()
        };
        on_client_set_game_time(&mut harness.world, &ctx, req)
    }

    #[test]
    fn the_wait_clock_moves_to_its_absolute_minute_and_echoes_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        let target = 49 * MINUTES_PER_DAY + 1104;

        let rsp = client_set(&mut harness, testing::OWNER, target);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!((rsp.client_game_time, rsp.game_time), (7, target));
        assert_eq!(game_minutes(&harness.world), u64::from(target));
    }

    #[test]
    fn the_wait_clock_respects_the_lock() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        lock_game_time(&mut harness.world, TimeLock::Locked);
        let start = game_minutes(&harness.world);

        let rsp = client_set(&mut harness, testing::OWNER, MINUTES_PER_DAY + 600);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(game_minutes(&harness.world), start);
    }

    #[test]
    fn a_locked_time_answers_success_without_change_unless_forced() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        lock_game_time(&mut harness.world, TimeLock::Locked);
        let start = game_minutes(&harness.world);

        assert_eq!(
            change(&mut harness, testing::OWNER, 600, 0),
            Retcode::SUCC.0
        );
        assert_eq!(game_minutes(&harness.world), start);

        let forced = ChangeGameTimeReq {
            game_time: 600,
            is_force_set: true,
            ..ChangeGameTimeReq::default()
        };
        let rsp = change_rsp(&mut harness, testing::OWNER, forced);
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(game_minutes(&harness.world), 600);
    }

    #[test]
    fn the_response_echoes_the_requested_minute() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        harness.join(owner, scene);
        advance(&mut harness.world, 600_000);

        let req = ChangeGameTimeReq {
            game_time: 540,
            extra_days: 1,
            ..ChangeGameTimeReq::default()
        };
        let rsp = change_rsp(&mut harness, testing::OWNER, req);
        assert_eq!((rsp.cur_game_time, rsp.extra_days), (540, 1));
        assert_eq!(game_minutes(&harness.world), 2 * 1440 + 540);
    }

    #[test]
    fn only_the_scene_owner_may_change_the_time_within_two_extra_days() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        let guest = harness.add_player(Uid(20));
        let start = game_minutes(&harness.world);

        assert_eq!(
            change(&mut harness, testing::OWNER, 600, 0),
            Retcode::FAIL.0
        );
        harness.join(owner, scene);
        harness.join(guest, scene);
        assert_eq!(change(&mut harness, Uid(20), 600, 0), Retcode::FAIL.0);
        assert_eq!(
            change(&mut harness, testing::OWNER, 600, 3),
            Retcode::FAIL.0
        );
        assert_eq!(
            change(&mut harness, testing::OWNER, 1441, 0),
            Retcode::FAIL.0
        );
        assert_eq!(game_minutes(&harness.world), start);

        assert_eq!(
            change(&mut harness, testing::OWNER, 1440, 2),
            Retcode::SUCC.0
        );
        assert_eq!(game_minutes(&harness.world), 3 * 1440);
    }

    fn lua_notifies(harness: &mut testing::Harness) -> Vec<(Recipient, PlayerGameTimeByLuaNotify)> {
        harness.sent::<PlayerGameTimeByLuaNotify>()
    }

    #[test]
    fn skip_game_time_moves_on_and_tells_the_scene_by_lua() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        let guest = harness.add_player(Uid(20));
        harness.join(owner, scene);
        harness.join(guest, scene);
        lock_game_time(&mut harness.world, TimeLock::Locked);
        advance(&mut harness.world, 600_000);
        harness.sent::<PlayerGameTimeNotify>();
        harness.settle();
        let changes = harness.events::<GameTimeChanged>().len();

        skip_game_time(&mut harness.world, owner, scene, 480, 1).unwrap();

        let skipped = game_minutes(&harness.world);
        assert_eq!(skipped, 480);
        assert!(harness.sent::<PlayerGameTimeNotify>().is_empty());
        let sent = lua_notifies(&mut harness);
        let to: Vec<Recipient> = sent.iter().map(|(to, _)| to.clone()).collect();
        assert_eq!(
            to,
            [
                Recipient::Player(testing::OWNER),
                Recipient::Player(Uid(20))
            ]
        );
        let notify = &sent[0].1;
        assert_eq!(
            (notify.uid, notify.game_time, notify.sim_speed),
            (1, 480, 1)
        );
        harness.settle();
        assert_eq!(harness.events::<GameTimeChanged>().len(), changes + 1);
    }

    #[test]
    fn skip_game_time_refuses_zero_a_day_and_more_and_a_guest() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        let guest = harness.add_player(Uid(20));
        harness.join(owner, scene);
        harness.join(guest, scene);
        let start = game_minutes(&harness.world);

        let zero = skip_game_time(&mut harness.world, owner, scene, 0, 1);
        let too_long = skip_game_time(&mut harness.world, owner, scene, 1441, 1);
        let by_guest = skip_game_time(&mut harness.world, guest, scene, 60, 1);

        assert!(matches!(zero, Err(SceneError::GameTimeOutOfRange { .. })));
        assert!(matches!(
            too_long,
            Err(SceneError::GameTimeOutOfRange { .. })
        ));
        assert!(matches!(by_guest, Err(SceneError::NotSceneOwner(Uid(20)))));
        assert_eq!(game_minutes(&harness.world), start);
        assert!(lua_notifies(&mut harness).is_empty());

        skip_game_time(&mut harness.world, owner, scene, 1440, 0).unwrap();
        assert_eq!(game_minutes(&harness.world), start + 1440);
    }

    #[test]
    fn a_gm_time_set_moves_a_locked_clock_to_the_next_such_minute_and_refuses_a_guest() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let owner = harness.player(harness.owner);
        let guest = harness.add_player(Uid(20));
        harness.join(owner, scene);
        harness.join(guest, scene);
        advance(&mut harness.world, 600_000);
        lock_game_time(&mut harness.world, TimeLock::Locked);

        let by_guest = set_game_time_by_gm(&mut harness.world, guest, 390);
        assert!(matches!(by_guest, Err(SceneError::NotSceneOwner(Uid(20)))));
        assert_eq!(game_minutes(&harness.world), 600);

        let minutes = set_game_time_by_gm(&mut harness.world, owner, 390).unwrap();

        assert_eq!(minutes, 1440 + 390);
        assert_eq!(game_minutes(&harness.world), 1440 + 390);
        let owned = crate::world::owned_world(&harness.world).unwrap();
        assert_eq!(owned.game_ms, (1440 + 390) * GAME_MS_PER_MINUTE);
        let later = set_game_time_by_gm(&mut harness.world, owner, 1200).unwrap();
        assert_eq!(later, 1440 + 1200);
    }

    #[test]
    fn the_owners_spawn_restores_the_saved_game_clock_and_lock() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);
        let saved = crate::world::OwnedWorld {
            game_ms: 90_000,
            game_lock: TimeLock::Locked,
            ..crate::world::OwnedWorld::default()
        };
        harness.world.entity_mut(owner).insert(saved);
        harness.run_spawned(owner);
        assert_eq!(game_minutes(&harness.world), 90);
        advance(&mut harness.world, 60_000);
        assert_eq!(game_minutes(&harness.world), 90);
    }

    #[test]
    fn a_new_owner_starts_at_the_init_game_time_with_time_and_weather_locked() {
        let mut harness = testing::harness();
        let owner = harness.player(harness.owner);

        on_first_login(&mut harness.world, owner);
        advance(&mut harness.world, 60_000);

        assert_eq!(game_minutes(&harness.world), 438);
        let owned = harness.world.get::<OwnedWorld>(owner).unwrap();
        assert_eq!(owned.game_ms, 438_000);
        assert_eq!(owned.game_lock, TimeLock::Locked);
        assert_eq!(owned.weather_lock, WeatherLock::Locked);
    }

    #[test]
    fn the_init_game_time_reads_fractional_hours() {
        let row = |value: &str| ConstValueRow {
            name: INIT_GAME_TIME.to_owned(),
            value: vec![value.to_owned()],
        };
        let consts = |rows| ConstValues::from_rows("consts", rows).unwrap();

        assert_eq!(init_game_minutes(&consts(vec![row("7.31")])), 438);
        assert_eq!(init_game_minutes(&consts(vec![row("x")])), 0);
        assert_eq!(init_game_minutes(&consts(vec![])), 0);
    }

    #[test]
    fn the_hour_timer_fires_at_each_game_hour() {
        let mut harness = testing::harness();
        advance(&mut harness.world, 59_000);
        harness.settle();
        assert!(harness.events::<GameHourPassed>().is_empty());
        advance(&mut harness.world, 1_000);
        advance(&mut harness.world, 60_000);
        harness.settle();
        let hours: Vec<u32> = harness
            .events::<GameHourPassed>()
            .iter()
            .map(|event| event.hour)
            .collect();
        assert_eq!(hours, [1, 2]);
    }
}
