//! Battle pass level math, as official `BattlePassSchedule::addPoint`.

/// `need(level)` is the points from `level` to the next, `None` past the last row.
pub fn add_points(
    level: u32,
    point: u32,
    amount: u32,
    need: impl Fn(u32) -> Option<u32>,
) -> (u32, u32) {
    if need(level + 1).is_none() {
        return (level, point);
    }

    let (mut level, mut point) = (level, point.saturating_add(amount));
    while let Some(cost) = need(level) {
        if point < cost || need(level + 1).is_none() {
            break;
        }
        level += 1;
        point -= cost;
    }
    (level, point)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Levels 0 to 3, 1000 points each.
    fn need(level: u32) -> Option<u32> {
        (level <= 3).then_some(1000)
    }

    #[test]
    fn points_carry_over_level_boundaries() {
        assert_eq!(add_points(0, 400, 2100, need), (2, 500));
        assert_eq!(add_points(1, 0, 999, need), (1, 999));
    }

    #[test]
    fn the_last_level_keeps_its_leftover_but_takes_no_more() {
        assert_eq!(add_points(2, 900, 1500, need), (3, 1400));
        assert_eq!(add_points(3, 1400, 500, need), (3, 1400));
    }
}
