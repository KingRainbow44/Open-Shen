use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use metrics::{
    Unit, counter, describe_counter, describe_gauge, describe_histogram, gauge, histogram,
};
use open_shen_ecs::prelude::WorldKind;
use open_shen_world_scene::aoi::AoiStats;

/// Per world, read through `WorldHandle::run`, and `/metrics` serves the sum over every world.
#[derive(Clone, Debug, Default)]
pub struct WorldStats {
    pub inputs: u64,
    pub ticks: u64,
    pub timers_fired: u64,
    pub signals: u64,
    pub guard_trips: u64,
    pub panics: u64,
    pub frames_sent: u64,
    pub slow_inputs: u64,
}

impl WorldStats {
    pub(crate) fn input(&mut self) {
        self.inputs += 1;
        counter!("open_shen_game_inputs_total").increment(1);
    }

    pub(crate) fn tick(&mut self) {
        self.ticks += 1;
        counter!("open_shen_game_ticks_total").increment(1);
    }

    pub(crate) fn timers_fired(&mut self, count: u32) {
        self.timers_fired += u64::from(count);
        counter!("open_shen_game_timers_fired_total").increment(u64::from(count));
    }

    pub(crate) fn signals(&mut self, count: u32) {
        self.signals += u64::from(count);
        counter!("open_shen_game_signals_total").increment(u64::from(count));
    }

    pub(crate) fn guard_trip(&mut self) {
        self.guard_trips += 1;
        counter!("open_shen_game_guard_trips_total").increment(1);
    }

    pub(crate) fn panic(&mut self) {
        self.panics += 1;
        counter!("open_shen_game_panics_total").increment(1);
    }

    pub(crate) fn frames_sent(&mut self, count: u64) {
        self.frames_sent += count;
        counter!("open_shen_game_frames_sent_total").increment(count);
    }

    pub(crate) fn slow_input(&mut self) {
        self.slow_inputs += 1;
        counter!("open_shen_game_slow_inputs_total").increment(1);
    }
}

/// The count so far when this failure should be logged: the first, then each power of two.
pub(crate) fn throttle(failures: &AtomicU32) -> Option<u32> {
    let count = failures.fetch_add(1, Ordering::Relaxed) + 1;
    (count == 1 || count.is_power_of_two()).then_some(count)
}

/// Adds what `now` grew by since `seen` to the AOI counters, then remembers `now` in `seen`.
pub(crate) fn aoi_growth(seen: &mut AoiStats, now: &AoiStats) {
    let fields = [
        ("aoi_recomputes_total", &mut seen.recomputes, now.recomputes),
        (
            "aoi_relocations_total",
            &mut seen.relocations,
            now.relocations,
        ),
        ("aoi_appears_total", &mut seen.appears, now.appears),
        ("aoi_disappears_total", &mut seen.disappears, now.disappears),
        ("aoi_slow_ticks_total", &mut seen.slow_ticks, now.slow_ticks),
    ];
    for (name, seen, now) in fields {
        counter!(name).increment(now.saturating_sub(*seen));
        *seen = now;
    }
}

pub(crate) fn input_seconds(elapsed: Duration) {
    histogram!("open_shen_game_input_seconds").record(elapsed.as_secs_f64());
}

/// A tick longer than its `period` overruns, and the next one starts late.
pub(crate) fn tick_seconds(elapsed: Duration, period: Duration) {
    histogram!("open_shen_game_tick_seconds").record(elapsed.as_secs_f64());
    if elapsed > period {
        counter!("open_shen_game_tick_overruns_total").increment(1);
    }
}

/// How long after its scheduled instant a tick started: a busy runtime shows here first.
pub(crate) fn tick_lateness(late: Duration) {
    histogram!("open_shen_game_tick_lateness_seconds").record(late.as_secs_f64());
}

/// The configured tick period, so a load test judges ticks by this server's own budget.
pub(crate) fn record_tick_period(period: Duration) {
    gauge!("open_shen_game_tick_period_seconds").set(period.as_secs_f64());
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum DropReason {
    Full,
    Gone,
    NoRoute,
    Decode,
    Repeat,
}

impl DropReason {
    const fn label(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Gone => "gone",
            Self::NoRoute => "no_route",
            Self::Decode => "decode",
            Self::Repeat => "repeat",
        }
    }
}

pub(crate) fn oversize_frame() {
    counter!("open_shen_game_oversize_frames_total").increment(1);
}

pub(crate) fn count_dropped(reason: DropReason) {
    counter!("open_shen_game_inbound_dropped_total", "reason" => reason.label()).increment(1);
}

fn kind_label(kind: WorldKind) -> &'static str {
    match kind {
        WorldKind::Big => "big",
        WorldKind::Home => "home",
    }
}

pub(crate) fn world_started(kind: WorldKind) {
    gauge!("open_shen_game_worlds", "kind" => kind_label(kind)).increment(1);
}

pub(crate) fn world_stopped(kind: WorldKind) {
    gauge!("open_shen_game_worlds", "kind" => kind_label(kind)).decrement(1);
}

/// Help text only, as the exporter lists a metric once it is first recorded, not before.
pub(crate) fn describe() {
    describe_gauge!("open_shen_game_worlds", "World tasks running, by kind.");
    describe_counter!(
        "open_shen_game_inputs_total",
        "Client packets run by world tasks."
    );
    describe_counter!("open_shen_game_ticks_total", "Tick schedule runs.");
    describe_histogram!(
        "open_shen_game_tick_seconds",
        Unit::Seconds,
        "One tick's run and flush."
    );
    describe_counter!(
        "open_shen_game_tick_overruns_total",
        "Ticks that ran past the tick period."
    );
    describe_histogram!(
        "open_shen_game_tick_lateness_seconds",
        Unit::Seconds,
        "From a tick's scheduled instant to its start."
    );
    describe_gauge!(
        "open_shen_game_tick_period_seconds",
        Unit::Seconds,
        "The configured tick period, 1 / tick_hz."
    );
    describe_counter!("open_shen_game_timers_fired_total", "World timers fired.");
    describe_counter!(
        "open_shen_game_signals_total",
        "Events and intents delivered by settle."
    );
    describe_counter!(
        "open_shen_game_guard_trips_total",
        "Settles stopped by the signal or round guard."
    );
    describe_counter!(
        "open_shen_game_quest_exec_failures_total",
        "Quest execs that failed, by exec type."
    );
    describe_counter!(
        "open_shen_game_panics_total",
        "Panics caught in world tasks."
    );
    describe_counter!(
        "open_shen_game_frames_sent_total",
        "Frames flushed to gates."
    );
    describe_counter!(
        "open_shen_game_slow_inputs_total",
        "Packets that took longer than slow_input_ms to handle and flush."
    );
    describe_counter!(
        "open_shen_game_inbound_dropped_total",
        "Client packets dropped before a handler, by reason."
    );
    describe_counter!(
        "open_shen_game_oversize_frames_total",
        "Outgoing frames dropped for passing the tunnel frame cap; their receivers are kicked."
    );
    describe_histogram!(
        "open_shen_game_input_seconds",
        Unit::Seconds,
        "From a packet's arrival to the end of its flush."
    );
    describe_counter!("aoi_recomputes_total", "Full AOI view recomputes.");
    describe_counter!(
        "aoi_relocations_total",
        "Entities moved to another AOI cell or room."
    );
    describe_counter!(
        "aoi_appears_total",
        "Entities added to a player's AOI view."
    );
    describe_counter!(
        "aoi_disappears_total",
        "Entities removed from a player's AOI view."
    );
    describe_counter!(
        "aoi_slow_ticks_total",
        "Ticks whose update_sight took over 5 ms."
    );
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::AtomicU64;
    use std::sync::{Arc, Mutex};

    use metrics::{Counter, Gauge, Histogram, Key, KeyName, Metadata, Recorder, SharedString};

    use super::*;

    /// Unlabelled counters by name, for `metrics::with_local_recorder`.
    #[derive(Default)]
    struct Counters(Mutex<HashMap<String, Arc<AtomicU64>>>);

    impl Counters {
        fn get(&self, name: &str) -> u64 {
            let counters = self.0.lock().unwrap();
            counters
                .get(name)
                .map_or(0, |count| count.load(Ordering::Relaxed))
        }
    }

    impl Recorder for Counters {
        fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn register_counter(&self, key: &Key, _: &Metadata<'_>) -> Counter {
            let mut counters = self.0.lock().unwrap();
            let name = key.name().to_owned();

            Counter::from_arc(counters.entry(name).or_default().clone())
        }

        fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
            Gauge::noop()
        }

        fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
            Histogram::noop()
        }
    }

    fn aoi_counters(counters: &Counters) -> [u64; 5] {
        [
            "aoi_recomputes_total",
            "aoi_relocations_total",
            "aoi_appears_total",
            "aoi_disappears_total",
            "aoi_slow_ticks_total",
        ]
        .map(|name| counters.get(name))
    }

    #[test]
    fn aoi_counters_grow_by_the_aoi_stats_delta_of_each_wake() {
        let counters = Counters::default();
        let mut seen = AoiStats::default();
        let first = AoiStats {
            recomputes: 3,
            relocations: 1,
            appears: 10,
            disappears: 0,
            slow_ticks: 1,
        };

        metrics::with_local_recorder(&counters, || aoi_growth(&mut seen, &first));
        assert_eq!(aoi_counters(&counters), [3, 1, 10, 0, 1]);

        let second = AoiStats {
            recomputes: 5,
            relocations: 1,
            appears: 12,
            disappears: 4,
            slow_ticks: 1,
        };

        metrics::with_local_recorder(&counters, || {
            aoi_growth(&mut seen, &second);
            aoi_growth(&mut seen, &second);
        });

        assert_eq!(aoi_counters(&counters), [5, 1, 12, 4, 1]);
    }

    #[test]
    fn only_a_tick_past_its_period_counts_as_an_overrun() {
        let counters = Counters::default();
        let period = Duration::from_millis(100);
        metrics::with_local_recorder(&counters, || {
            tick_seconds(Duration::from_millis(40), period);
            tick_seconds(period, period);
            tick_seconds(Duration::from_millis(130), period);
        });

        assert_eq!(counters.get("open_shen_game_tick_overruns_total"), 1);
    }
}
