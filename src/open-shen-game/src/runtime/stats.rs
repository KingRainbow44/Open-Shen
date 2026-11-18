use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use metrics::{
    Unit, counter, describe_counter, describe_gauge, describe_histogram, gauge, histogram,
};
use open_shen_ecs::prelude::WorldKind;

/// Per world, read through `WorldHandle::run`; `/metrics` serves the sum over every world.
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

pub(crate) fn input_seconds(elapsed: Duration) {
    histogram!("open_shen_game_input_seconds").record(elapsed.as_secs_f64());
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum DropReason {
    Full,
    Gone,
    NoRoute,
    Decode,
}

impl DropReason {
    const fn label(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Gone => "gone",
            Self::NoRoute => "no_route",
            Self::Decode => "decode",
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

/// Help text only; the exporter lists a metric once it is first recorded, not before.
pub(crate) fn describe() {
    describe_gauge!("open_shen_game_worlds", "World tasks running, by kind.");
    describe_counter!(
        "open_shen_game_inputs_total",
        "Client packets run by world tasks."
    );
    describe_counter!("open_shen_game_ticks_total", "Tick schedule runs.");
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
}
