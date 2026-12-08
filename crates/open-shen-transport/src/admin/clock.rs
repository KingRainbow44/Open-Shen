//! The `Clock` op's arithmetic: the region's new offset and the lines that report it.

use open_shen_types::UnixMillis;

use super::{AdminError, clock_op};
use crate::address::identity::Region;

/// The latest a clock may read: the client keeps times in `u32` seconds.
const LATEST_MS: i64 = 4_294_967_295_000;

/// The offset after `change` from real time `now`.
///
/// A clock outside 1970..=2106 is refused.
pub(super) fn next_offset(
    current: Option<i64>,
    change: &clock_op::Change,
    now: UnixMillis,
) -> Result<i64, AdminError> {
    let now = i64::try_from(now.0).unwrap_or(i64::MAX);
    let offset = match change {
        clock_op::Change::SetUnixMs(at) => {
            i64::try_from(*at).unwrap_or(i64::MAX).saturating_sub(now)
        }
        clock_op::Change::ShiftMs(by) => current.ok_or_else(unreadable)?.saturating_add(*by),
        clock_op::Change::Reset(_) => 0,
    };

    let reads = now.saturating_add(offset);
    if !(0..=LATEST_MS).contains(&reads) {
        let refused = "the clock would read before 1970 or after 2106";
        return Err(AdminError::BadArgument(refused.to_owned()));
    }

    Ok(offset)
}

fn unreadable() -> AdminError {
    let refused = "the stored clock does not read; set or reset it instead";
    AdminError::Internal(refused.to_owned())
}

/// What the operator reads back.
///
/// A lower offset warns that times saved at the later clock wait.
pub(super) fn clock_lines(
    region: &Region,
    before: Option<i64>,
    after: i64,
    now: UnixMillis,
) -> Vec<String> {
    let reads = i64::try_from(now.0)
        .unwrap_or(i64::MAX)
        .saturating_add(after);
    let at = jiff::Timestamp::from_millisecond(reads)
        .map_or_else(|_| reads.to_string(), |at| at.to_string());
    let region = region.as_str();
    let mut lines = vec![format!(
        "region {region} clock reads {at}, offset {:+}s",
        after / 1000
    )];
    if before.is_some_and(|before| after < before) {
        let held = "times saved at the later clock, such as cooldowns, wait out the difference";
        let client = "connected 7.2 clients keep forward-dated state, such as the resin dialog \
                      throttle, until restarted";
        lines.extend([held.to_owned(), client.to_owned()]);
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: UnixMillis = UnixMillis(1_795_000_000_000);

    fn refused(result: Result<i64, AdminError>) -> bool {
        matches!(result, Err(AdminError::BadArgument(_)))
    }

    #[test]
    fn set_shift_and_reset_give_the_new_offset() {
        let set = clock_op::Change::SetUnixMs(1_796_011_200_000);
        let shift = clock_op::Change::ShiftMs(-7);
        let reset = clock_op::Change::Reset(true);

        assert_eq!(next_offset(Some(5), &set, NOW), Ok(1_011_200_000));
        assert_eq!(next_offset(Some(5), &shift, NOW), Ok(-2));
        assert_eq!(next_offset(Some(5), &reset, NOW), Ok(0));
    }

    #[test]
    fn a_clock_before_1970_or_past_2106_is_refused() {
        let epoch = clock_op::Change::ShiftMs(-1_795_000_000_000);
        let before = clock_op::Change::ShiftMs(-1_795_000_000_001);
        let latest = clock_op::Change::SetUnixMs(4_294_967_295_000);
        let after = clock_op::Change::SetUnixMs(4_294_967_296_000);
        let overflow = clock_op::Change::ShiftMs(i64::MAX);

        assert_eq!(next_offset(Some(0), &epoch, NOW), Ok(-1_795_000_000_000));
        assert!(refused(next_offset(Some(0), &before, NOW)));
        assert_eq!(next_offset(Some(0), &latest, NOW), Ok(2_499_967_295_000));
        assert!(refused(next_offset(Some(0), &after, NOW)));
        assert!(refused(next_offset(Some(i64::MAX), &overflow, NOW)));
    }

    #[test]
    fn an_unreadable_stored_clock_still_takes_a_set_or_reset_but_no_shift() {
        let set = clock_op::Change::SetUnixMs(1_796_011_200_000);
        let shift = clock_op::Change::ShiftMs(1);
        let reset = clock_op::Change::Reset(true);

        assert_eq!(next_offset(None, &set, NOW), Ok(1_011_200_000));
        assert_eq!(next_offset(None, &reset, NOW), Ok(0));
        assert!(matches!(
            next_offset(None, &shift, NOW),
            Err(AdminError::Internal(_))
        ));
        assert_eq!(
            clock_lines(&Region::new("dev").unwrap(), None, 0, NOW).len(),
            1
        );
    }

    #[test]
    fn the_reply_names_the_time_and_warns_when_the_offset_went_down() {
        let dev = Region::new("dev").unwrap();

        let forward = clock_lines(&dev, Some(0), 86_400_000, NOW);
        let back = clock_lines(&dev, Some(86_400_000), -1_000, NOW);

        assert_eq!(
            forward,
            ["region dev clock reads 2026-11-19T11:06:40Z, offset +86400s"]
        );
        assert_eq!(
            back[0],
            "region dev clock reads 2026-11-18T11:06:39Z, offset -1s"
        );
        assert_eq!(
            back[1],
            "times saved at the later clock, such as cooldowns, wait out the difference"
        );
        assert_eq!(
            back[2],
            "connected 7.2 clients keep forward-dated state, such as the resin dialog throttle, \
             until restarted"
        );
        assert_eq!(back.len(), 3);
    }
}
