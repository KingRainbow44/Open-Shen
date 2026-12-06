use std::any::{Any, TypeId, type_name};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};

use tracing::{error, trace, warn};

use crate::plugin::RegistryError;
use crate::prelude::*;

/// A fact; any number of subscribers, run in registration order.
pub trait Event: fmt::Debug + Send + Sync + 'static {
    /// False only for an event whose subscriber caps its own loops, as world-group does per group.
    const COUNTS_TOWARD_CAP: bool = true;

    /// Once this entity is despawned, settle hands the event to no further subscriber.
    fn subject(&self) -> Option<Entity> {
        None
    }
}

/// A request for exactly one executor, usually across the seam.
pub trait Intent: fmt::Debug + Send + Sync + 'static {}

/// One FIFO for every event and intent, so nested pushes flatten in push order.
#[derive(Resource, Default)]
pub struct SignalQueue {
    pending: VecDeque<Signal>,
    rerun_react: bool,
    clears: u64,
}

struct Signal {
    kind: SignalKind,
    capped: bool,
    type_id: TypeId,
    type_name: &'static str,
    payload: Box<dyn Any + Send + Sync>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignalKind {
    Event,
    Intent,
}

impl SignalQueue {
    pub fn event<E: Event>(&mut self, event: E) {
        self.push(SignalKind::Event, E::COUNTS_TOWARD_CAP, event);
    }

    pub fn intent<I: Intent>(&mut self, intent: I) {
        self.push(SignalKind::Intent, true, intent);
    }

    /// Asks settle for one more react pass even if no signal is pending.
    pub fn rerun_react(&mut self) {
        self.rerun_react = true;
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Counts `clear` calls: a signal pushed before the latest one was never delivered.
    pub fn clears(&self) -> u64 {
        self.clears
    }

    /// Drops every pending signal and a pending rerun request.
    pub fn clear(&mut self) -> usize {
        self.clears += 1;
        self.rerun_react = false;
        let dropped = self.pending.len();
        self.pending.clear();
        dropped
    }

    fn push<T: Send + Sync + 'static>(&mut self, kind: SignalKind, capped: bool, payload: T) {
        self.pending.push_back(Signal {
            kind,
            capped,
            type_id: TypeId::of::<T>(),
            type_name: type_name::<T>(),
            payload: Box::new(payload),
        });
    }

    /// Clears the queue, naming the first ten dropped signals with `first` leading.
    fn drain_sample(&mut self, first: Option<&'static str>) -> (usize, Vec<&'static str>) {
        let names = first
            .into_iter()
            .chain(self.pending.iter().map(|signal| signal.type_name));
        let sample = names.take(TRIP_SAMPLE).collect();
        let dropped = self.clear() + usize::from(first.is_some());
        (dropped, sample)
    }
}

const TRIP_SAMPLE: usize = 10;

pub fn emit<E: Event>(world: &mut World, event: E) {
    world.resource_mut::<SignalQueue>().event(event);
}

pub fn request<I: Intent>(world: &mut World, intent: I) {
    world.resource_mut::<SignalQueue>().intent(intent);
}

type Subscriber = Box<dyn Fn(&mut World, &dyn Any) + Send + Sync>;
type Executor = Box<dyn Fn(&mut World, Box<dyn Any + Send + Sync>) + Send + Sync>;

#[derive(Default)]
pub struct Routes {
    by_type: HashMap<TypeId, Route>,
}

enum Route {
    Event { subscribers: Vec<Subscriber> },
    Intent { executor: Executor },
}

impl Routes {
    pub(crate) fn subscribe<E: Event>(
        &mut self,
        subscriber: fn(&mut World, &E),
    ) -> Result<(), RegistryError> {
        let route = self
            .by_type
            .entry(TypeId::of::<E>())
            .or_insert_with(|| Route::Event {
                subscribers: Vec::new(),
            });
        let Route::Event { subscribers } = route else {
            return Err(RegistryError::RouteKindConflict(type_name::<E>()));
        };
        subscribers.push(Box::new(move |world, payload| {
            let event = payload
                .downcast_ref::<E>()
                .expect("routes are keyed by the payload's TypeId");
            let despawned = event
                .subject()
                .filter(|subject| world.get_entity(*subject).is_err());
            if let Some(subject) = despawned {
                trace!("dropped {} for despawned {subject}", type_name::<E>());
                return;
            }

            subscriber(world, event);
        }));
        Ok(())
    }

    pub(crate) fn execute<I: Intent>(
        &mut self,
        executor: fn(&mut World, I),
    ) -> Result<(), RegistryError> {
        match self.by_type.get(&TypeId::of::<I>()) {
            Some(Route::Intent { .. }) => {
                return Err(RegistryError::DuplicateExecutor(type_name::<I>()));
            }
            Some(Route::Event { .. }) => {
                return Err(RegistryError::RouteKindConflict(type_name::<I>()));
            }
            None => {}
        }
        let executor: Executor = Box::new(move |world, payload| {
            let intent = payload
                .downcast::<I>()
                .expect("routes are keyed by the payload's TypeId");
            executor(world, *intent);
        });
        self.by_type
            .insert(TypeId::of::<I>(), Route::Intent { executor });
        Ok(())
    }

    fn deliver(&self, world: &mut World, signal: Signal) {
        match (self.by_type.get(&signal.type_id), signal.kind) {
            (Some(Route::Event { subscribers }), SignalKind::Event) => {
                for subscriber in subscribers {
                    subscriber(world, signal.payload.as_ref());
                }
            }
            (Some(Route::Intent { executor }), SignalKind::Intent) => {
                executor(world, signal.payload);
            }
            (None, SignalKind::Event) => trace!("no subscriber for event {}", signal.type_name),
            (None, SignalKind::Intent) => {
                static UNROUTED: AtomicU32 = AtomicU32::new(0);
                let count = UNROUTED.fetch_add(1, Ordering::Relaxed) + 1;
                if count == 1 || count.is_power_of_two() {
                    warn!(
                        "dropped intent {} with no executor ({count} so far)",
                        signal.type_name
                    );
                }
            }
            (Some(_), kind) => {
                static MISMATCHED: AtomicU32 = AtomicU32::new(0);
                let count = MISMATCHED.fetch_add(1, Ordering::Relaxed) + 1;
                if count == 1 || count.is_power_of_two() {
                    error!(
                        "dropped {} pushed as {kind:?}, routed as the other ({count} so far)",
                        signal.type_name
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SettleLimits {
    /// Per settle, so per wake: official's 800 caps one root event's cascade, not a whole wake.
    pub max_signals: u32,
    pub max_rounds: u32,
}

impl Default for SettleLimits {
    fn default() -> Self {
        Self {
            max_signals: 4096,
            max_rounds: 16,
        }
    }
}

#[derive(Debug, Default)]
pub struct SettleReport {
    pub signals: u32,
    pub rounds: u32,
    pub tripped: Option<GuardTrip>,
}

/// `sample` holds the type names of the first ten dropped signals.
#[derive(Debug)]
pub enum GuardTrip {
    Signals {
        dropped: usize,
        sample: Vec<&'static str>,
    },
    Rounds {
        dropped: usize,
        sample: Vec<&'static str>,
    },
}

/// Delivers every pending signal, runs `react`, and repeats while either pushes more.
pub fn settle(
    world: &mut World,
    routes: &Routes,
    react: &mut Schedule,
    limits: SettleLimits,
) -> SettleReport {
    let mut report = SettleReport::default();
    let mut counted = 0;
    loop {
        while let Some(signal) = world.resource_mut::<SignalQueue>().pending.pop_front() {
            if signal.capped {
                if counted >= limits.max_signals {
                    let (dropped, sample) = world
                        .resource_mut::<SignalQueue>()
                        .drain_sample(Some(signal.type_name));
                    report.tripped = Some(GuardTrip::Signals { dropped, sample });
                    return report;
                }
                counted += 1;
            }
            report.signals += 1;
            routes.deliver(world, signal);
        }

        react.run(world);
        report.rounds += 1;

        let mut queue = world.resource_mut::<SignalQueue>();
        if queue.is_empty() && !queue.rerun_react {
            return report;
        }
        queue.rerun_react = false;
        if report.rounds >= limits.max_rounds {
            let (dropped, sample) = queue.drain_sample(None);
            report.tripped = Some(GuardTrip::Rounds { dropped, sample });
            return report;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Ping(u32);
    impl Event for Ping {}

    #[derive(Debug)]
    struct Pong(u32);
    impl Event for Pong {}

    #[derive(Debug)]
    struct SelfCapped;
    impl Event for SelfCapped {
        const COUNTS_TOWARD_CAP: bool = false;
    }

    #[derive(Debug)]
    struct Hit(Entity);
    impl Event for Hit {
        fn subject(&self) -> Option<Entity> {
            Some(self.0)
        }
    }

    #[derive(Debug)]
    struct Refresh(String);
    impl Intent for Refresh {}

    #[derive(Debug)]
    struct Orphan;
    impl Intent for Orphan {}

    #[derive(Resource, Default)]
    struct Log(Vec<String>);

    fn log(world: &mut World, line: String) {
        world.resource_mut::<Log>().0.push(line);
    }

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<SignalQueue>();
        world.init_resource::<Log>();
        world
    }

    fn lines(world: &World) -> Vec<&str> {
        world
            .resource::<Log>()
            .0
            .iter()
            .map(String::as_str)
            .collect()
    }

    fn empty_react() -> Schedule {
        Schedule::default()
    }

    #[test]
    fn events_of_different_types_are_delivered_in_push_order() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| log(world, format!("ping {}", ping.0)))
            .unwrap();
        routes
            .subscribe::<Pong>(|world, pong| log(world, format!("pong {}", pong.0)))
            .unwrap();
        emit(&mut world, Ping(1));
        emit(&mut world, Pong(2));
        emit(&mut world, Ping(3));

        let report = settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), ["ping 1", "pong 2", "ping 3"]);
        assert_eq!(report.signals, 3);
        assert!(report.tripped.is_none());
    }

    #[test]
    fn events_pushed_by_a_subscriber_run_after_the_pending_ones() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| {
                log(world, format!("ping {}", ping.0));
                emit(world, Pong(ping.0));
            })
            .unwrap();
        routes
            .subscribe::<Pong>(|world, pong| log(world, format!("pong {}", pong.0)))
            .unwrap();
        emit(&mut world, Ping(1));
        emit(&mut world, Ping(2));

        settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), ["ping 1", "ping 2", "pong 1", "pong 2"]);
    }

    #[test]
    fn every_subscriber_sees_an_event_in_registration_order() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| log(world, format!("first {}", ping.0)))
            .unwrap();
        routes
            .subscribe::<Ping>(|world, ping| log(world, format!("second {}", ping.0)))
            .unwrap();
        emit(&mut world, Ping(9));

        settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), ["first 9", "second 9"]);
    }

    #[test]
    fn an_event_about_a_despawned_entity_reaches_no_subscriber() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Hit>(|world, hit| log(world, format!("hit {}", hit.0)))
            .unwrap();
        let gone = world.spawn_empty().id();
        let alive = world.spawn_empty().id();
        emit(&mut world, Hit(gone));
        emit(&mut world, Hit(alive));
        world.despawn(gone);

        settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), [format!("hit {alive}")]);
    }

    #[test]
    fn an_intent_is_moved_into_its_single_executor() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .execute::<Refresh>(|world, refresh| log(world, refresh.0))
            .unwrap();
        request(&mut world, Refresh("suite 2".to_owned()));

        settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), ["suite 2"]);
    }

    #[test]
    fn an_unrouted_intent_is_dropped_without_stopping_settle() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| log(world, format!("ping {}", ping.0)))
            .unwrap();
        request(&mut world, Orphan);
        emit(&mut world, Ping(1));

        let report = settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world), ["ping 1"]);
        assert!(report.tripped.is_none());
        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn an_event_routed_as_an_intent_is_dropped() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .execute::<Refresh>(|world, refresh| log(world, refresh.0))
            .unwrap();
        world
            .resource_mut::<SignalQueue>()
            .pending
            .push_back(Signal {
                kind: SignalKind::Event,
                capped: true,
                type_id: TypeId::of::<Refresh>(),
                type_name: type_name::<Refresh>(),
                payload: Box::new(Refresh("wrong kind".to_owned())),
            });

        settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert!(lines(&world).is_empty());
    }

    #[test]
    fn routing_a_type_as_both_event_and_intent_fails() {
        #[derive(Debug)]
        struct Both;
        impl Event for Both {}
        impl Intent for Both {}

        let mut routes = Routes::default();
        routes.subscribe::<Both>(|_, _| {}).unwrap();
        assert!(matches!(
            routes.execute::<Both>(|_, _| {}),
            Err(RegistryError::RouteKindConflict(_))
        ));
        assert!(matches!(
            routes
                .execute::<Refresh>(|_, _| {})
                .and_then(|()| routes.execute::<Refresh>(|_, _| {})),
            Err(RegistryError::DuplicateExecutor(_))
        ));
    }

    #[test]
    fn settle_trips_after_4096_signals_and_clears_the_queue() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| emit(world, Ping(ping.0 + 1)))
            .unwrap();
        emit(&mut world, Ping(0));
        emit(&mut world, Pong(0));

        let report = settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(report.signals, 4096);
        let Some(GuardTrip::Signals { dropped, sample }) = report.tripped else {
            panic!("expected a signal trip, got {:?}", report.tripped);
        };
        assert_eq!(dropped, 1);
        assert_eq!(sample.len(), 1);
        assert!(sample[0].ends_with("Ping"));
        assert!(world.resource::<SignalQueue>().is_empty());
        assert_eq!(world.resource::<SignalQueue>().clears(), 1);
    }

    #[test]
    fn a_burst_of_events_outside_the_cap_is_delivered_in_full() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<SelfCapped>(|world, _| log(world, "self capped".to_owned()))
            .unwrap();
        for _ in 0..2000 {
            emit(&mut world, SelfCapped);
        }
        emit(&mut world, Ping(0));

        let report = settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert_eq!(lines(&world).len(), 2000);
        assert_eq!(report.signals, 2001);
        assert!(report.tripped.is_none());
    }

    #[test]
    fn events_outside_the_cap_do_not_hide_a_capped_endless_loop() {
        let mut world = world();
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, ping| {
                emit(world, SelfCapped);
                emit(world, Ping(ping.0 + 1));
            })
            .unwrap();
        routes.subscribe::<SelfCapped>(|_, _| {}).unwrap();
        emit(&mut world, Ping(0));

        let report = settle(
            &mut world,
            &routes,
            &mut empty_react(),
            SettleLimits::default(),
        );
        assert!(matches!(report.tripped, Some(GuardTrip::Signals { .. })));
        assert!(world.resource::<SignalQueue>().is_empty());
    }

    #[test]
    fn settle_runs_react_again_while_react_pushes_signals() {
        #[derive(Resource, Default)]
        struct Remaining(u32);

        fn push_while_remaining(world: &mut World) {
            let mut remaining = world.resource_mut::<Remaining>();
            if remaining.0 == 0 {
                return;
            }
            remaining.0 -= 1;
            emit(world, Ping(0));
        }

        let mut world = world();
        world.insert_resource(Remaining(2));
        let mut routes = Routes::default();
        routes
            .subscribe::<Ping>(|world, _| log(world, "ping".to_owned()))
            .unwrap();
        let mut react = empty_react();
        react.add_systems(push_while_remaining);

        let report = settle(&mut world, &routes, &mut react, SettleLimits::default());
        assert_eq!(report.rounds, 3);
        assert_eq!(lines(&world), ["ping", "ping"]);
    }

    #[test]
    fn settle_runs_react_again_when_rerun_is_requested() {
        #[derive(Resource, Default)]
        struct Runs(u32);

        fn rerun_once(world: &mut World) {
            world.resource_mut::<Runs>().0 += 1;
            if world.resource::<Runs>().0 == 1 {
                world.resource_mut::<SignalQueue>().rerun_react();
            }
        }

        let mut world = world();
        world.init_resource::<Runs>();
        let mut react = empty_react();
        react.add_systems(rerun_once);

        let report = settle(
            &mut world,
            &Routes::default(),
            &mut react,
            SettleLimits::default(),
        );
        assert_eq!(report.rounds, 2);
        assert_eq!(world.resource::<Runs>().0, 2);
        assert!(report.tripped.is_none());
    }

    #[test]
    fn settle_stops_after_the_round_limit() {
        fn always_push(world: &mut World) {
            emit(world, Pong(0));
        }

        let mut world = world();
        let mut react = empty_react();
        react.add_systems(always_push);
        let limits = SettleLimits {
            max_signals: 800,
            max_rounds: 4,
        };

        let report = settle(&mut world, &Routes::default(), &mut react, limits);
        assert_eq!(report.rounds, 4);
        let Some(GuardTrip::Rounds { dropped, sample }) = report.tripped else {
            panic!("expected a round trip, got {:?}", report.tripped);
        };
        assert_eq!(dropped, 1);
        assert!(sample[0].ends_with("Pong"));
        assert!(world.resource::<SignalQueue>().is_empty());
    }
}
