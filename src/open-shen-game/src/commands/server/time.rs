//! The `time` command: moves the region's game clock through the router's `Clock` op.

use open_shen_commands::arg::{BadDuration, duration_seconds};
use open_shen_commands::{ArgType, Args, CommandDef, Failure, arg, command, literal};
use open_shen_transport::admin::{AdminOp, ClockOp, admin_op, clock_op};

use crate::commands::line::handler::Handler;
use crate::commands::stock_op;

const INSTANT_EXAMPLE: &str = "2026-11-30T04:00:00Z";
const SHIFT_EXAMPLE: &str = "+7d, -1h30m or 90";

pub(in crate::commands) fn time() -> CommandDef<Handler> {
    command("time", "command.time")
        .summary("Move the region's game clock, or put it back to real time.")
        .then(
            literal("set")
                .summary("Set the clock to an RFC 3339 time.")
                .then(arg("time", ArgType::word("<RFC 3339 time>")).runs(Handler::Op(set_op))),
        )
        .then(
            literal("shift")
                .summary("Move the clock by days, hours, minutes and seconds.")
                .then(arg("duration", ArgType::word("<+-duration>")).runs(Handler::Op(shift_op))),
        )
        .then(
            literal("reset")
                .summary("Put the clock back to real time.")
                .runs(Handler::Op(reset_op)),
        )
}

fn set_op(args: &Args) -> Result<AdminOp, Failure> {
    clock(clock_op::Change::SetUnixMs(instant_ms(args.str("time")?)?))
}

fn shift_op(args: &Args) -> Result<AdminOp, Failure> {
    clock(clock_op::Change::ShiftMs(shift_ms(args.str("duration")?)?))
}

fn reset_op(_: &Args) -> Result<AdminOp, Failure> {
    clock(clock_op::Change::Reset(true))
}

fn clock(change: clock_op::Change) -> Result<AdminOp, Failure> {
    let clock = ClockOp { change: Some(change), ..ClockOp::default() };

    Ok(stock_op(admin_op::Op::Clock(clock)))
}

/// Unix millis of an RFC 3339 instant.
///
/// One before 1970 is refused, as `UnixMillis` holds none.
fn instant_ms(word: &str) -> Result<u64, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not a time after 1970. Write it like {INSTANT_EXAMPLE}."
        ))
    };
    let instant: jiff::Timestamp = word.parse().map_err(|_| bad())?;

    u64::try_from(instant.as_millisecond()).map_err(|_| bad())
}

/// An optional sign, then `duration_seconds`'s form, in milliseconds.
fn shift_ms(word: &str) -> Result<i64, Failure> {
    let (sign, magnitude) = match word.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, word.strip_prefix('+').unwrap_or(word)),
    };

    let too_long = || Failure::invalid(format!("\"{word}\" is too long a shift for the clock."));
    let seconds = duration_seconds(magnitude).map_err(|bad| match bad {
        BadDuration::Malformed => Failure::invalid(format!(
            "\"{word}\" is not a duration. Write it like {SHIFT_EXAMPLE}."
        )),
        BadDuration::Overflow => too_long(),
    })?;

    let ms = seconds.checked_mul(1_000).ok_or_else(too_long)?;

    Ok(sign * ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{op, refused};

    fn change(line: &str) -> clock_op::Change {
        let admin_op::Op::Clock(ClockOp { change, .. }) = op(time(), line) else {
            panic!("{line} built another op");
        };

        change.expect("a built clock op names its change")
    }

    #[test]
    fn time_set_takes_an_rfc_3339_instant_after_1970() {
        let monday = clock_op::Change::SetUnixMs(1_796_011_200_000);

        assert_eq!(change("time set 2026-11-30T04:00:00Z"), monday);
        assert_eq!(change("time SET 2026-11-30T12:00:00+08:00"), monday);
        assert_eq!(
            change("time set 1970-01-01T00:00:00Z"),
            clock_op::Change::SetUnixMs(0)
        );
        for bad in ["1969-12-31T23:59:59Z", "2026-11-30", "monday"] {
            assert_eq!(
                refused(time(), &format!("time set {bad}")),
                format!(
                    "Error: \"{bad}\" is not a time after 1970. Write it like {INSTANT_EXAMPLE}."
                )
            );
        }

        assert!(refused(time(), "time set").starts_with("Error: "));
    }

    #[test]
    fn time_shift_signs_a_duration_and_moves_by_milliseconds() {
        let shift = |by: &str| change(&format!("time shift {by}"));
        let cases = [
            ("+7d", 604_800_000),
            ("-1d12h", -129_600_000),
            ("90m", 5_400_000),
            ("1h30s", 3_630_000),
            ("90", 90_000),
            ("-90", -90_000),
            ("+0", 0),
            ("-1h30m", -5_400_000),
            ("7D", 604_800_000),
        ];

        for (by, ms) in cases {
            assert_eq!(shift(by), clock_op::Change::ShiftMs(ms), "{by}");
        }
    }

    #[test]
    fn time_shift_refuses_a_malformed_duration_or_a_second_sign() {
        for bad in [
            "+", "-", "d", "7x", "7d7", "1h-2m", "+-1d", "--5", "30s1m", "1m1m",
        ] {
            assert_eq!(
                refused(time(), &format!("time shift {bad}")),
                format!("Error: \"{bad}\" is not a duration. Write it like {SHIFT_EXAMPLE}.")
            );
        }
    }

    #[test]
    fn time_shift_refuses_more_than_the_clock_holds() {
        for bad in [
            "+106751991168d",
            "-9223372036854775807",
            "99999999999999999999s",
        ] {
            assert_eq!(
                refused(time(), &format!("time shift {bad}")),
                format!("Error: \"{bad}\" is too long a shift for the clock.")
            );
        }
    }

    #[test]
    fn time_reset_takes_no_arguments() {
        assert_eq!(change("time reset"), clock_op::Change::Reset(true));
        for line in ["time reset now", "time", "time later"] {
            assert!(refused(time(), line).starts_with("Error: "), "{line}");
        }
    }
}
