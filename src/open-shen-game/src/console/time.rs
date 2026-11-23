//! The `time` command: moves the region's game clock through the router's `Clock` op.

use open_shen_transport::admin::{AdminOp, ClockOp, admin_op, clock_op};

use super::args::{ArgError, ArgReader, Names};

pub(super) const TIME_USAGE: &str = "time set <RFC 3339> | time shift <+-duration> | time reset";

const INSTANT_EXAMPLE: &str = "2026-11-30T04:00:00Z";
const SHIFT_EXAMPLE: &str = "+7d, -1d12h or 90m";

/// `set` takes the instant the clock reads now, `shift` days, hours, minutes and seconds.
pub(super) fn parse(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let verb = args.word("set|shift|reset")?.to_ascii_lowercase();
    let change = match verb.as_str() {
        "set" => clock_op::Change::SetUnixMs(instant_ms(args.word("time")?)?),
        "shift" => clock_op::Change::ShiftMs(shift_ms(args.word("duration")?)?),
        "reset" => clock_op::Change::Reset(true),
        _ => return Err(ArgError::UnknownChoice(verb)),
    };
    let clock = ClockOp {
        change: Some(change),
        ..ClockOp::default()
    };

    Ok(AdminOp {
        op: Some(admin_op::Op::Clock(clock)),
        ..AdminOp::default()
    })
}

/// Unix millis of an RFC 3339 instant; one before 1970 is refused, as `UnixMillis` holds none.
fn instant_ms(word: &str) -> Result<u64, ArgError> {
    let bad = || ArgError::BadFormat {
        what: "time",
        example: INSTANT_EXAMPLE,
        got: word.to_owned(),
    };
    let instant: jiff::Timestamp = word.parse().map_err(|_| bad())?;

    u64::try_from(instant.as_millisecond()).map_err(|_| bad())
}

/// A signed sum of `<n>d`, `<n>h`, `<n>m` and `<n>s` groups, in milliseconds.
fn shift_ms(word: &str) -> Result<i64, ArgError> {
    let bad = || ArgError::BadFormat {
        what: "duration",
        example: SHIFT_EXAMPLE,
        got: word.to_owned(),
    };
    let (sign, mut rest) = match word.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, word.strip_prefix('+').unwrap_or(word)),
    };
    if rest.is_empty() {
        return Err(bad());
    }

    let mut total: i64 = 0;
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (number, tail) = rest.split_at(digits);
        let mut tail = tail.chars();
        let unit = tail.next().and_then(unit_ms).ok_or_else(bad)?;
        let number: i64 = number.parse().map_err(|_| bad())?;
        let group = number.checked_mul(unit).ok_or_else(bad)?;
        total = total.checked_add(group).ok_or_else(bad)?;
        rest = tail.as_str();
    }

    Ok(sign * total)
}

fn unit_ms(unit: char) -> Option<i64> {
    match unit {
        'd' => Some(86_400_000),
        'h' => Some(3_600_000),
        'm' => Some(60_000),
        's' => Some(1_000),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{Lang, NameIndex, QuestTables};

    use super::*;
    use crate::console::args::tokenize;

    fn change(line: &str) -> Result<clock_op::Change, ArgError> {
        let (index, quests) = (NameIndex::default(), QuestTables::default());
        let names = Names {
            index: &index,
            lang: Lang::En,
            quests: &quests,
        };
        let words = tokenize(line).unwrap();
        let mut args = ArgReader::new(&words);

        let parsed = parse(&mut args, &names)?;
        args.finish()?;

        let Some(admin_op::Op::Clock(ClockOp { change, .. })) = parsed.op else {
            panic!("{line} parsed into another op");
        };
        Ok(change.expect("a parsed clock op names its change"))
    }

    fn bad(what: &'static str, example: &'static str, got: &str) -> ArgError {
        ArgError::BadFormat {
            what,
            example,
            got: got.to_owned(),
        }
    }

    #[test]
    fn time_set_takes_an_rfc_3339_instant_after_1970() {
        let monday = Ok(clock_op::Change::SetUnixMs(1_796_011_200_000));

        assert_eq!(change("set 2026-11-30T04:00:00Z"), monday);
        assert_eq!(change("SET 2026-11-30T12:00:00+08:00"), monday);
        assert_eq!(
            change("set 1970-01-01T00:00:00Z"),
            Ok(clock_op::Change::SetUnixMs(0))
        );
        for refused in ["1969-12-31T23:59:59Z", "2026-11-30", "monday"] {
            let expected = Err(bad("time", INSTANT_EXAMPLE, refused));
            assert_eq!(change(&format!("set {refused}")), expected, "{refused}");
        }
        assert_eq!(change("set"), Err(ArgError::Missing("time")));
    }

    #[test]
    fn time_shift_sums_day_hour_minute_and_second_groups() {
        let shift = |line: &str| change(&format!("shift {line}"));

        assert_eq!(shift("+7d"), Ok(clock_op::Change::ShiftMs(604_800_000)));
        assert_eq!(shift("-1d12h"), Ok(clock_op::Change::ShiftMs(-129_600_000)));
        assert_eq!(shift("90m"), Ok(clock_op::Change::ShiftMs(5_400_000)));
        assert_eq!(shift("1h30s"), Ok(clock_op::Change::ShiftMs(3_630_000)));
        assert_eq!(change("shift"), Err(ArgError::Missing("duration")));
    }

    #[test]
    fn time_shift_refuses_a_bare_number_an_unknown_unit_or_an_overflow() {
        let overflow = "+106751991168d";
        for refused in [
            "7", "+", "-", "d", "7x", "7d7", "1h-2m", "+-1d", "7D", overflow,
        ] {
            let expected = Err(bad("duration", SHIFT_EXAMPLE, refused));
            assert_eq!(change(&format!("shift {refused}")), expected, "{refused}");
        }
    }

    #[test]
    fn time_reset_takes_no_arguments() {
        assert_eq!(change("reset"), Ok(clock_op::Change::Reset(true)));
        assert_eq!(
            change("reset now"),
            Err(ArgError::TrailingArgs("now".to_owned()))
        );
        assert_eq!(change(""), Err(ArgError::Missing("set|shift|reset")));
        assert_eq!(
            change("later"),
            Err(ArgError::UnknownChoice("later".to_owned()))
        );
    }
}
