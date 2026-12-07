use std::collections::HashMap;
use std::time::{Duration, Instant};

use open_shen_proto::MessageKind;

use crate::config::{CmdFrequency, LimitsConfig};

/// What the limit table makes of one client command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Pass,
    /// The window it closed ran past `frequency_limit`, which only logs.
    Logged,
    Discard,
    Disconnect,
}

#[derive(Clone, Copy, Debug, Default)]
struct Record {
    start: Option<Instant>,
    packets: u32,
}

/// Per-command windows of the commands `[gate.limits.cmd_frequency]` names, `window_ms` long.
pub(crate) struct CmdWindows {
    interval: Duration,
    limits: HashMap<MessageKind, CmdFrequency>,
    records: HashMap<MessageKind, Record>,
}

impl CmdWindows {
    pub fn new(limits: &LimitsConfig) -> Self {
        let named = |kind: &MessageKind| Some((*kind, *limits.cmd_frequency.get(kind.name())?));
        Self {
            interval: Duration::from_millis(limits.window_ms),
            limits: MessageKind::ALL.iter().filter_map(named).collect(),
            records: HashMap::new(),
        }
    }

    /// Counts one packet against its limit.
    ///
    /// Inside a window only the discard rate holds, the packet past it judges it.
    pub fn hit(&mut self, kind: MessageKind, now: Instant) -> Verdict {
        let Some(limit) = self.limits.get(&kind) else {
            return Verdict::Pass;
        };

        let record = self.records.entry(kind).or_default();
        record.packets += 1;
        let Some(start) = record.start else {
            record.start = Some(now);
            return Verdict::Pass;
        };

        let elapsed = now.duration_since(start);
        if elapsed < self.interval {
            let window_ms = self.interval.as_millis() as f32;
            if exceeds(record.packets, limit.discard_packet_freq_limit, window_ms) {
                return Verdict::Discard;
            }
            return Verdict::Pass;
        }

        let packets = std::mem::take(&mut record.packets);
        record.start = None;
        let elapsed_ms = elapsed.as_millis() as f32;

        if exceeds(packets, limit.disconnect_freq_limit, elapsed_ms) {
            Verdict::Disconnect
        } else if exceeds(packets, limit.discard_packet_freq_limit, elapsed_ms) {
            Verdict::Discard
        } else if exceeds(packets, limit.frequency_limit, elapsed_ms) {
            Verdict::Logged
        } else {
            Verdict::Pass
        }
    }
}

/// Rates are packets a second over a span in ms, a rate of 0 is off.
fn exceeds(packets: u32, rate: f32, span_ms: f32) -> bool {
    rate != 0.0 && packets as f32 > 0.001 * rate * span_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows(kind: MessageKind, limit: CmdFrequency) -> CmdWindows {
        let limits = LimitsConfig {
            window_ms: 1000,
            cmd_frequency: [(kind.name().to_owned(), limit)].into(),
            ..LimitsConfig::default()
        };
        CmdWindows::new(&limits)
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_command_without_a_row_always_passes() {
        let limit = CmdFrequency {
            discard_packet_freq_limit: 1.0,
            ..CmdFrequency::default()
        };
        let mut windows = windows(MessageKind::PingReq, limit);
        let start = Instant::now();

        let verdicts: Vec<Verdict> = (0..50)
            .map(|ms| windows.hit(MessageKind::EnterSceneReadyReq, at(start, ms)))
            .collect();

        assert!(verdicts.iter().all(|verdict| *verdict == Verdict::Pass));
    }

    #[test]
    fn a_burst_past_the_discard_rate_drops_the_rest_of_its_window() {
        let limit = CmdFrequency {
            discard_packet_freq_limit: 10.0,
            ..CmdFrequency::default()
        };
        let mut windows = windows(MessageKind::PingReq, limit);
        let start = Instant::now();

        let verdicts: Vec<Verdict> = (0..12)
            .map(|ms| windows.hit(MessageKind::PingReq, at(start, ms)))
            .collect();

        assert!(
            verdicts[..10]
                .iter()
                .all(|verdict| *verdict == Verdict::Pass)
        );
        assert_eq!(verdicts[10..], [Verdict::Discard, Verdict::Discard]);
    }

    #[test]
    fn the_packet_past_the_window_judges_it_against_each_rate() {
        let limit = CmdFrequency {
            frequency_limit: 2.0,
            disconnect_freq_limit: 5.0,
            ..CmdFrequency::default()
        };
        let mut logged = windows(MessageKind::PingReq, limit);
        let mut closed = windows(MessageKind::PingReq, limit);
        let start = Instant::now();

        for ms in 0..3 {
            assert_eq!(
                logged.hit(MessageKind::PingReq, at(start, ms)),
                Verdict::Pass
            );
        }
        for ms in 0..7 {
            assert_eq!(
                closed.hit(MessageKind::PingReq, at(start, ms)),
                Verdict::Pass
            );
        }

        let late = at(start, 1001);
        assert_eq!(logged.hit(MessageKind::PingReq, late), Verdict::Logged);
        assert_eq!(closed.hit(MessageKind::PingReq, late), Verdict::Disconnect);
    }

    #[test]
    fn a_judged_window_starts_again_at_the_next_packet() {
        let limit = CmdFrequency {
            disconnect_freq_limit: 5.0,
            ..CmdFrequency::default()
        };
        let mut windows = windows(MessageKind::PingReq, limit);
        let start = Instant::now();
        windows.hit(MessageKind::PingReq, at(start, 0));
        assert_eq!(
            windows.hit(MessageKind::PingReq, at(start, 1001)),
            Verdict::Pass
        );

        for ms in 1002..1007 {
            assert_eq!(
                windows.hit(MessageKind::PingReq, at(start, ms)),
                Verdict::Pass
            );
        }

        assert_eq!(
            windows.hit(MessageKind::PingReq, at(start, 2001)),
            Verdict::Pass
        );
        assert_eq!(
            windows.hit(MessageKind::PingReq, at(start, 2002)),
            Verdict::Disconnect
        );
    }
}
