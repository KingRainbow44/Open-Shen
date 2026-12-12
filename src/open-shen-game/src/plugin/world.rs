//! A world's plugin instances, created on first call and dropped with the world, and its timers.

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use open_shen_ecs::prelude::{
    Clock, Entity, Fired, Repeat, Resource, TimerId, TimerSpec, World, cancel, schedule,
};
use open_shen_plugin_host::wit::host::TimerRepeat;
use open_shen_plugin_host::wit::types::HostError;
use open_shen_plugin_host::{InstanceMode, PluginInstance, ThreadInstance, timer_delay};
use tracing::debug;

use super::GamePlugins;
use super::reads::scoped;
use crate::runtime::WorldHandle;

/// Per plugin per world.
const TIMER_CAP: usize = 256;
/// Per plugin per world wake: five world call deadlines.
const WAKE_BUDGET: Duration = Duration::from_millis(10);

/// A plugin's time in one world wake.
#[derive(Clone, Copy, Debug, Default)]
struct WakeBudget {
    spent: Duration,
    /// Faulted already this wake, so its calls are skipped until the next one.
    overran: bool,
}

#[derive(Resource)]
pub(crate) struct PluginWorld {
    plugins: Arc<GamePlugins>,
    id: u64,
    inputs: WorldHandle,
    /// The routing generation its `PluginListeners` came from.
    generation: u64,
    /// Never locked, since only `&mut` reaches it: the `Mutex` only makes the resource `Sync`.
    slots: Vec<Mutex<Slot>>,
    /// By plugin index, then the id the plugin was given.
    timers: Vec<BTreeMap<u64, Armed>>,
    next_timer: u64,
    /// Owns every plugin timer, so none is skipped as ownerless.
    anchor: Option<Entity>,
    /// By plugin index, reset on every wake.
    budgets: Vec<WakeBudget>,
}

enum Slot {
    Idle(Option<Box<PluginInstance>>),
    /// Out for a call, so a call that reaches the plugin again is refused.
    Busy,
}

/// The instance a call runs on: the world's own, or the one of the thread the call runs on.
enum Lent {
    World(Box<PluginInstance>),
    Thread(ThreadInstance),
}

impl Deref for Lent {
    type Target = PluginInstance;

    fn deref(&self) -> &PluginInstance {
        match self {
            Self::World(instance) => instance,
            Self::Thread(instance) => instance,
        }
    }
}

impl DerefMut for Lent {
    fn deref_mut(&mut self) -> &mut PluginInstance {
        match self {
            Self::World(instance) => instance,
            Self::Thread(instance) => instance,
        }
    }
}

struct Armed {
    timer: TimerId,
    tag: u64,
    once: bool,
}

impl PluginWorld {
    pub(super) fn new(plugins: Arc<GamePlugins>, inputs: WorldHandle, generation: u64) -> Self {
        let count = plugins.host.plugins().len();

        Self {
            plugins,
            id: inputs.id().get(),
            inputs,
            generation,
            slots: (0..count).map(|_| Mutex::new(Slot::Idle(None))).collect(),
            timers: (0..count).map(|_| BTreeMap::new()).collect(),
            next_timer: 1,
            anchor: None,
            budgets: vec![WakeBudget::default(); count],
        }
    }

    pub(super) fn plugins(&self) -> &Arc<GamePlugins> {
        &self.plugins
    }

    pub(super) fn inputs(&self) -> &WorldHandle {
        &self.inputs
    }

    /// Names the world task `id`, since unserved test handles all share one.
    #[cfg(test)]
    pub(super) fn serve_as(&mut self, id: u64) {
        self.id = id;
    }

    #[cfg(test)]
    pub(super) fn is_created(&mut self, plugin: usize) -> bool {
        matches!(self.slot(plugin), Some(Slot::Idle(Some(_))))
    }

    fn is_stale(&mut self, plugin: usize) -> bool {
        matches!(self.slot(plugin), Some(Slot::Idle(Some(instance))) if instance.is_stale())
    }

    fn slot(&mut self, plugin: usize) -> Option<&mut Slot> {
        let slot = self.slots.get_mut(plugin)?;

        Some(slot.get_mut().unwrap_or_else(PoisonError::into_inner))
    }

    fn overran(&self, plugin: usize) -> bool {
        self.budgets
            .get(plugin)
            .is_some_and(|budget| budget.overran)
    }

    /// The thread instance `asker` when one asked for what the call answers.
    fn take(&mut self, plugin: usize, asker: Option<u32>) -> Option<Lent> {
        if self.plugins.modes.get(plugin) == Some(&InstanceMode::Thread) {
            if let Some(thread) = asker {
                let lent = self.plugins.host.plugins()[plugin].asking_instance(thread, self.id);
                if lent.is_none() {
                    debug!(
                        plugin,
                        thread, "dropped an answer its thread instance can't take"
                    );
                }

                return lent.map(Lent::Thread);
            }

            let lent = self.plugins.thread_instance(plugin, self.id);
            if lent.is_none() {
                debug!(plugin, "skipped a call into a plugin already on the stack");
            }

            return lent.map(Lent::Thread);
        }

        match std::mem::replace(self.slot(plugin)?, Slot::Busy) {
            Slot::Idle(Some(instance)) => Some(Lent::World(instance)),
            Slot::Idle(None) => {
                let instance = self.plugins.world_instance(plugin, self.id);
                Some(Lent::World(Box::new(instance)))
            }
            Slot::Busy => {
                debug!(plugin, "skipped a call into a plugin already on the stack");
                None
            }
        }
    }

    /// Adds a call's time.
    ///
    /// Past `budget` the plugin faults once and sits out the rest of the wake.
    fn spend(&mut self, plugin: usize, spent: Duration, budget: Duration) {
        let Some(wake) = self.budgets.get_mut(plugin) else {
            return;
        };

        wake.spent += spent;
        if wake.spent > budget && !wake.overran {
            wake.overran = true;
            self.plugins.host.plugins()[plugin].overran(wake.spent, budget);
        }
    }
}

impl Drop for PluginWorld {
    fn drop(&mut self) {
        for plugin in self.plugins.host.plugins() {
            plugin.forget_world(self.id);
        }
    }
}

/// Fresh wake budgets, and after a reload the new listeners with each instance moved over.
pub(crate) fn wake(world: &mut World) {
    let Some(mut plugins) = world.get_resource_mut::<PluginWorld>() else {
        return;
    };
    plugins.budgets.fill(WakeBudget::default());
    let routing = plugins.plugins.routing();
    if routing.generation == plugins.generation {
        return;
    }

    world.insert_resource(routing.listeners.clone());
    let mut plugins = world.resource_mut::<PluginWorld>();
    plugins.generation = routing.generation;
    let stale: Vec<usize> = (0..plugins.slots.len())
        .filter(|&plugin| plugins.is_stale(plugin))
        .collect();
    for plugin in stale {
        // A fault is logged and counted by the instance.
        call(world, plugin, PluginInstance::renew);
    }
}

/// The plugin's id, which its saved bytes and audit rows go by.
pub(super) fn plugin_id(world: &World, plugin: usize) -> String {
    let plugins = world.resource::<PluginWorld>();

    plugins.plugins.host.plugins()[plugin].id().to_string()
}

/// Runs `run` on the plugin's world or thread instance, with the world readable through imports.
///
/// None without plugins, or with the plugin mid-call or past its wake budget.
pub(super) fn call<R>(
    world: &mut World,
    plugin: usize,
    run: impl FnOnce(&mut PluginInstance) -> R,
) -> Option<R> {
    if world.get_resource::<PluginWorld>()?.overran(plugin) {
        debug!(plugin, "skipped a call into a plugin past its wake budget");
        return None;
    }

    call_on(world, plugin, None, run)
}

/// As `call`, on thread instance `asker` when it asked for the answer `run` hands over.
///
/// Runs past the wake budget too, since a skipped answer would be lost.
pub(super) fn call_on<R>(
    world: &mut World,
    plugin: usize,
    asker: Option<u32>,
    run: impl FnOnce(&mut PluginInstance) -> R,
) -> Option<R> {
    let mut lent = world
        .get_resource_mut::<PluginWorld>()?
        .take(plugin, asker)?;
    // A thread instance's timers belong to the world, like its world-local rows.
    let owns_timers = matches!(lent, Lent::World(_));
    // The new build never set those timers, so their ids would mean nothing to it.
    if owns_timers && lent.is_stale() {
        cancel_all_timers(world, plugin);
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        scoped(world, plugin, || run(&mut lent))
    }));

    let (spent, budget) = (lent.take_spent(), wake_budget(&lent));
    if let Some(mut plugins) = world.get_resource_mut::<PluginWorld>() {
        plugins.spend(plugin, spent, budget);
    }

    // A faulted instance starts over, so the timers it set would wake a stranger.
    let fresh = result.is_err() || !lent.is_live() || lent.plugin().is_disabled();
    if owns_timers && fresh {
        cancel_all_timers(world, plugin);
    }
    give_back(world, plugin, lent, result.is_ok());

    match result {
        Ok(result) => Some(result),
        Err(panic) => panic::resume_unwind(panic),
    }
}

/// Puts the instance back for the next call, or drops it after a panic in the glue.
fn give_back(world: &mut World, plugin: usize, lent: Lent, returned: bool) {
    match lent {
        Lent::Thread(instance) => {
            if !returned {
                instance.discard();
            }
        }
        Lent::World(instance) => {
            if let Some(mut plugins) = world.get_resource_mut::<PluginWorld>()
                && let Some(slot) = plugins.slot(plugin)
            {
                *slot = Slot::Idle(returned.then_some(instance));
            }
        }
    }
}

/// The operator's longer call deadline stretches it, since one call may take that long.
fn wake_budget(instance: &PluginInstance) -> Duration {
    instance.deadline().max(WAKE_BUDGET)
}

pub(super) fn set_timer(
    world: &mut World,
    plugin: usize,
    delay_ms: u64,
    repeat: TimerRepeat,
    tag: u64,
) -> Result<u64, HostError> {
    let owner = anchor(world);
    let mut plugins = world.resource_mut::<PluginWorld>();
    if plugins.timers[plugin].len() >= TIMER_CAP {
        return Err(HostError::LimitReached("timers".into()));
    }
    let id = plugins.next_timer;
    plugins.next_timer += 1;

    let once = matches!(repeat, TimerRepeat::Once);
    let timer = arm(
        world,
        owner,
        plugin,
        id,
        timer_delay(delay_ms, repeat),
        once,
    )?;

    let mut plugins = world.resource_mut::<PluginWorld>();
    plugins.timers[plugin].insert(id, Armed { timer, tag, once });

    Ok(id)
}

/// Schedules plugin timer `id` on the world's `Timers`, through the `fire` trampoline.
fn arm(
    world: &mut World,
    owner: Entity,
    plugin: usize,
    id: u64,
    delay: Duration,
    once: bool,
) -> Result<TimerId, HostError> {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat: if once {
            Repeat::Once
        } else {
            Repeat::Every(delay)
        },
        owner,
        callback: fire,
        payload: payload(plugin, id),
    };

    schedule(world, spec).map_err(|error| HostError::InvalidArgument(error.to_string()))
}

pub(super) fn cancel_timer(world: &mut World, plugin: usize, id: u64) {
    let armed = world.resource_mut::<PluginWorld>().timers[plugin].remove(&id);
    if let Some(armed) = armed {
        cancel(world, armed.timer);
    }
}

fn cancel_all_timers(world: &mut World, plugin: usize) {
    let armed = match world.get_resource_mut::<PluginWorld>() {
        Some(mut plugins) => plugins.timers.get_mut(plugin).map(std::mem::take),
        None => None,
    };

    for armed in armed.unwrap_or_default().into_values() {
        cancel(world, armed.timer);
    }
}

fn anchor(world: &mut World) -> Entity {
    if let Some(anchor) = world.resource::<PluginWorld>().anchor {
        return anchor;
    }

    let anchor = world.spawn_empty().id();
    world.resource_mut::<PluginWorld>().anchor = Some(anchor);

    anchor
}

/// The plugin index above bit 32, the plugin's timer id below.
fn payload(plugin: usize, id: u64) -> u64 {
    ((plugin as u64) << 32) | (id & u64::from(u32::MAX))
}

fn fire(world: &mut World, fired: Fired) {
    let plugin = (fired.payload >> 32) as usize;
    let id = fired.payload & u64::from(u32::MAX);
    let Some(mut plugins) = world.get_resource_mut::<PluginWorld>() else {
        return;
    };
    let Some(armed) = plugins
        .timers
        .get(plugin)
        .and_then(|timers| timers.get(&id))
    else {
        return;
    };
    let (tag, once) = (armed.tag, armed.once);
    if plugins.overran(plugin) {
        // A repeating timer comes back anyway; a one-shot one would be lost.
        if once {
            rearm(world, plugin, id);
        }
        return;
    }

    if once {
        plugins.timers[plugin].remove(&id);
    }

    call(world, plugin, |instance| instance.on_timer(id, tag));
}

/// Fires one-shot timer `id` on the world's next pass, under a fresh wake budget.
fn rearm(world: &mut World, plugin: usize, id: u64) {
    let owner = anchor(world);
    let delay = timer_delay(0, TimerRepeat::Once);
    let timer = arm(world, owner, plugin, id, delay, true)
        .expect("a one-shot timer on the wall clock always schedules");

    let mut plugins = world.resource_mut::<PluginWorld>();
    if let Some(armed) = plugins.timers[plugin].get_mut(&id) {
        armed.timer = timer;
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PLUGIN_API, Plugin, spawn_player};
    use std::ptr;

    use open_shen_player_core::item::{self, BagLimits};
    use open_shen_plugin_host::wit::events::{Event, PlayerLogin};
    use open_shen_plugin_host::wit::storage::Host as _;
    use open_shen_types::{ItemId, Uid};

    use super::*;
    use crate::plugin::testing::{COMMANDS, Fixtures, LOGIN, SYSTEM_MESSAGE, demo, world};

    const NOTHING: Plugin = Plugin {
        name: "test-nothing",
        api: PLUGIN_API,
        build: |_| {},
    };
    const FIRST: Uid = Uid(10_001);
    const PRIMOGEM: ItemId = ItemId(201);

    fn greeter(test: &str) -> Fixtures {
        Fixtures::new(test).add("greeter", "greeter", &[LOGIN, COMMANDS, SYSTEM_MESSAGE], 0)
    }

    fn timers(world: &World) -> usize {
        world.resource::<PluginWorld>().timers[0].len()
    }

    #[test]
    fn a_plugin_mid_call_is_not_called_again() {
        let fixtures = greeter("reentry");
        let (mut world, _) = world(&fixtures.load(), NOTHING);

        let outer = world.resource_mut::<PluginWorld>().take(0, None);

        assert!(outer.is_some());
        assert!(call(&mut world, 0, |_| ()).is_none());
    }

    #[test]
    fn two_worlds_on_one_thread_share_its_instance_and_world_local_keeps_them_apart() {
        let fixtures = Fixtures::new("thread-worlds")
            .add("noop", "noop", &[], 0)
            .threaded("noop");
        let plugins = fixtures.load();
        let (mut first, _) = world(&plugins, NOTHING);
        let (mut second, _) = world(&plugins, NOTHING);
        second.resource_mut::<PluginWorld>().serve_as(2);
        let set = |world: &mut World, value: u8| {
            let row = Some(vec![value]);
            call(world, 0, |instance| {
                let set =
                    instance.call(|_, store| Ok(store.data_mut().world_set("hits".into(), row)));
                assert!(matches!(set, Ok(Ok(()))));
                ptr::from_ref::<PluginInstance>(instance)
            })
        };
        let get = |world: &mut World| {
            call(world, 0, |instance| {
                instance.call(|_, store| Ok(store.data_mut().world_get("hits".into())))
            })
        };

        let in_first = set(&mut first, 3).unwrap();
        let in_second = set(&mut second, 4).unwrap();

        assert!(ptr::eq(in_first, in_second));
        assert!(matches!(get(&mut first), Some(Ok(Ok(Some(row)))) if row == [3]));
        assert!(matches!(get(&mut second), Some(Ok(Ok(Some(row)))) if row == [4]));
    }

    #[test]
    fn a_thread_instance_keeps_the_world_timers_when_it_faults() {
        let fixtures = Fixtures::new("thread-timers")
            .add("panicker", "panicker", &[LOGIN], 0)
            .threaded("panicker");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        set_timer(&mut world, 0, 1_000, TimerRepeat::Every, 7).unwrap();
        let login = Event::PlayerLoggedIn(PlayerLogin { uid: 10_001, last_ms: 0, now_ms: 1 });

        let faulted = call(&mut world, 0, |instance| instance.on_event(&login));

        assert!(matches!(faulted, Some(Err(_))));
        assert_eq!(timers(&world), 1);
    }

    #[test]
    fn a_panic_mid_call_frees_the_plugin_for_the_next_call() {
        let fixtures = greeter("panic-slot");
        let (mut world, _) = world(&fixtures.load(), NOTHING);

        let panicked = panic::catch_unwind(AssertUnwindSafe(|| {
            call(&mut world, 0, |_| panic!("a bug in the glue"))
        }));

        assert!(panicked.is_err());
        assert_eq!(call(&mut world, 0, |_| 7), Some(7));
    }

    #[test]
    fn a_faulted_instance_loses_the_timers_it_set() {
        let fixtures = Fixtures::new("fault-timers").add("panicker", "panicker", &[LOGIN], 0);
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        set_timer(&mut world, 0, 1_000, TimerRepeat::Every, 7).unwrap();
        let login = Event::PlayerLoggedIn(PlayerLogin { uid: 10_001, last_ms: 0, now_ms: 1 });

        let faulted = call(&mut world, 0, |instance| instance.on_event(&login));

        assert!(matches!(faulted, Some(Err(_))));
        assert_eq!(timers(&world), 0);
    }

    #[test]
    fn timers_past_the_cap_are_refused_until_one_is_cancelled() {
        let fixtures = greeter("timer-cap");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        let set = |world: &mut World| set_timer(world, 0, 1_000, TimerRepeat::Once, 7);
        let first = set(&mut world).unwrap();
        for _ in 1..TIMER_CAP {
            set(&mut world).unwrap();
        }

        assert!(matches!(set(&mut world), Err(HostError::LimitReached(_))));
        cancel_timer(&mut world, 0, first);
        assert!(set(&mut world).is_ok());
    }

    /// Plugin 0 past its budget for the rest of this wake.
    fn overrun(world: &mut World) {
        world.resource_mut::<PluginWorld>().budgets[0].overran = true;
    }

    fn fired(world: &World, id: u64) -> Fired {
        Fired {
            id: world.resource::<PluginWorld>().timers[0][&id].timer,
            owner: Entity::PLACEHOLDER,
            payload: payload(0, id),
            late: Duration::ZERO,
        }
    }

    #[test]
    fn an_answer_still_reaches_a_plugin_past_its_wake_budget() {
        let fixtures = greeter("budget-answer");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        overrun(&mut world);

        assert_eq!(call(&mut world, 0, |_| ()), None);
        assert_eq!(call_on(&mut world, 0, None, |_| ()), Some(()));
    }

    #[test]
    fn a_one_shot_timer_skipped_past_the_wake_budget_fires_after_the_next_wake() {
        let fixtures = greeter("budget-timer");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        let id = set_timer(&mut world, 0, 1_000, TimerRepeat::Once, 7).unwrap();
        overrun(&mut world);

        let skipped = fired(&world, id);
        fire(&mut world, skipped);
        let kept = timers(&world);
        wake(&mut world);
        let rearmed = fired(&world, id);
        fire(&mut world, rearmed);

        assert_eq!(kept, 1);
        assert_eq!(timers(&world), 0);
    }

    #[test]
    fn a_plugin_past_its_wake_budget_faults_once_and_sits_out_the_wake() {
        let fixtures = greeter("wake-budget");
        let plugins = fixtures.load();
        let (mut world, _) = world(&plugins, NOTHING);
        let budget = call(&mut world, 0, |instance| wake_budget(instance)).unwrap();
        world.resource_mut::<PluginWorld>().budgets[0].spent = budget;

        let over = call(&mut world, 0, |instance| instance.call(|_, _| Ok(())));
        let skipped = call(&mut world, 0, |_| ());
        let faults = plugins.host.plugins()[0].faults_total();
        wake(&mut world);
        let next_wake = call(&mut world, 0, |_| ());

        assert!(matches!(over, Some(Ok(()))));
        assert_eq!(skipped, None);
        assert_eq!(faults, 1);
        assert_eq!(next_wake, Some(()));
    }

    #[test]
    fn a_wake_after_a_reload_moves_the_world_over_and_drops_its_timers() {
        let fixtures = greeter("reload-wake");
        let plugins = fixtures.load();
        let (mut world, _) = world(&plugins, NOTHING);
        let started = call(&mut world, 0, |instance| instance.call(|_, _| Ok(())));
        set_timer(&mut world, 0, 1_000, TimerRepeat::Every, 7).unwrap();
        let id = plugins.host.plugins()[0].id().clone();
        assert!(matches!(started, Some(Ok(()))));

        plugins.host.reload(&id).unwrap();
        wake(&mut world);

        assert_eq!(timers(&world), 0);
        assert!(!world.resource_mut::<PluginWorld>().is_stale(0));
        assert!(world.resource_mut::<PluginWorld>().is_created(0));
    }

    /// `uid` logs in to the C# demo's world, its call running on the demo's thread instance.
    fn demo_login(world: &mut World, uid: Uid) {
        let login = Event::PlayerLoggedIn(PlayerLogin { uid: uid.0, last_ms: 0, now_ms: 1 });
        let called = call(world, 0, |instance| instance.on_event(&login));

        assert!(matches!(called, Some(Ok(()))));
    }

    #[test]
    fn the_csharp_demo_grants_160_primogems_on_login() {
        let fixtures = demo("demo-login");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        world.insert_resource(BagLimits::default());
        let player = spawn_player(&mut world, FIRST).unwrap();

        demo_login(&mut world, FIRST);

        assert_eq!(item::count(&world, player, PRIMOGEM), 160);
    }

    #[test]
    #[ignore = "measures wall-clock limits; run alone on an idle machine with --ignored"]
    fn the_csharp_demo_starts_and_grants_within_the_default_limits() {
        let fixtures = demo("demo-default-limits").at_default_limits("demo");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        world.insert_resource(BagLimits::default());
        let player = spawn_player(&mut world, FIRST).unwrap();

        demo_login(&mut world, FIRST);

        assert_eq!(item::count(&world, player, PRIMOGEM), 160);
    }

    #[test]
    fn a_fired_one_shot_timer_is_forgotten_and_a_repeating_one_kept() {
        let fixtures = greeter("timer-fire");
        let (mut world, _) = world(&fixtures.load(), NOTHING);
        let once = set_timer(&mut world, 0, 1_000, TimerRepeat::Once, 7).unwrap();
        let every = set_timer(&mut world, 0, 1_000, TimerRepeat::Every, 8).unwrap();
        let fired = |world: &World, id| Fired {
            id: world.resource::<PluginWorld>().timers[0][&id].timer,
            owner: Entity::PLACEHOLDER,
            payload: payload(0, id),
            late: Duration::ZERO,
        };

        let (once, every) = (fired(&world, once), fired(&world, every));
        fire(&mut world, once);
        fire(&mut world, every);

        assert_eq!(timers(&world), 1);
        assert!(world.resource_mut::<PluginWorld>().is_created(0));
    }
}
