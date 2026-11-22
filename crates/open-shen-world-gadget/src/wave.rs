//! Official `CreateGadgetWave`'s layout: a suite's gadgets on random cells of a box grid.

use open_shen_ecs::prelude::*;
use open_shen_types::Vec3;

/// Official refuses a suite with more gadgets than this.
pub const MAX_WAVE_GADGETS: usize = 80;

/// `count` cell centres in creation order, or `None` where official answers -1.
pub fn wave_layout(
    bounding: Vec3,
    size: Vec3,
    center: Vec3,
    offset_y: u32,
    count: usize,
    rng: &mut WorldRng,
) -> Option<Vec<Vec3>> {
    if count > MAX_WAVE_GADGETS {
        return None;
    }
    let grid = grid(bounding, size)?;
    let cells = grid[1].wrapping_mul(grid[0]).wrapping_mul(grid[2]);
    let count = u32::try_from(count).ok()?;
    if count > cells {
        return None;
    }

    let mut picked = pick_cells(cells, count, |bound| rng.range(0..=bound));
    for last in (1..picked.len()).rev() {
        let bound = u32::try_from(last + 1).ok()?;
        let swap = usize::try_from(rng.below(bound)).ok()?;
        picked.swap(last, swap);
    }

    let place = |cell| cell_pos(cell, grid, bounding, size, center, offset_y);
    Some(picked.into_iter().map(place).collect())
}

/// Cells per axis, each `bounding / size` truncated; `None` for a size or axis official refuses.
fn grid(bounding: Vec3, size: Vec3) -> Option<[u32; 3]> {
    let axes = [
        (bounding.x, size.x),
        (bounding.y, size.y),
        (bounding.z, size.z),
    ];
    if axes
        .iter()
        .any(|(whole, cell)| *whole < f32::EPSILON || *cell < f32::EPSILON)
    {
        return None;
    }

    // Official casts through `int`; the sizes are positive, so the cast is a truncation.
    let counts = axes.map(|(whole, cell)| (whole / cell) as i32 as u32);
    counts.iter().all(|count| *count != 0).then_some(counts)
}

/// Official's selection sampling: exactly `count` distinct cells below `total`, ascending.
fn pick_cells(total: u32, count: u32, mut roll: impl FnMut(u32) -> u32) -> Vec<u32> {
    let mut picked = Vec::with_capacity(count as usize);
    let mut left = count;
    for cell in 0..total {
        if left == 0 {
            break;
        }
        if roll(total - cell - 1) < left {
            picked.push(cell);
            left -= 1;
        }
    }

    picked
}

/// Official's cell centre; y divides by the z count in float, as official does.
fn cell_pos(
    cell: u32,
    grid: [u32; 3],
    bounding: Vec3,
    size: Vec3,
    center: Vec3,
    offset_y: u32,
) -> Vec3 {
    let [_, rows, depth] = grid;
    let base = |half: f32, at: f32, whole: f32| half / 2.0 + at - whole / 2.0;
    let column = (cell / rows / depth) as i32 as f32;
    let row = (cell % depth.wrapping_mul(rows)) as i32 as f32;
    let layer = (cell % depth) as i32 as f32;

    Vec3::new(
        column * size.x + base(size.x, center.x, bounding.x),
        size.y * row / depth as i32 as f32
            + (base(size.y, center.y, bounding.y) + offset_y as i32 as f32),
        layer * size.z + base(size.z, center.z, bounding.z),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Vec3 = Vec3::new(10.0, 4.0, 6.0);
    const CELL: Vec3 = Vec3::new(2.0, 2.0, 2.0);

    #[test]
    fn the_grid_truncates_each_axis_and_refuses_a_tiny_size_or_an_empty_axis() {
        assert_eq!(grid(BOX, CELL), Some([5, 2, 3]));
        assert_eq!(grid(Vec3::new(5.9, 4.0, 6.0), CELL), Some([2, 2, 3]));
        assert_eq!(grid(BOX, Vec3::new(2.0, 0.0, 2.0)), None);
        assert_eq!(grid(Vec3::new(0.0, 4.0, 6.0), CELL), None);
        assert_eq!(grid(Vec3::new(1.0, 4.0, 6.0), CELL), None);
    }

    #[test]
    fn a_cell_centre_follows_officials_axis_order_and_float_y() {
        let center = Vec3::new(100.0, 50.0, 200.0);

        let pos = cell_pos(17, [5, 2, 3], BOX, CELL, center, 1);

        assert_eq!(pos.x, 100.0);
        assert!((pos.y - (50.0 + 10.0 / 3.0)).abs() < 1e-4, "{}", pos.y);
        assert_eq!(pos.z, 202.0);
        let first = cell_pos(0, [5, 2, 3], BOX, CELL, center, 0);
        assert_eq!(first, Vec3::new(96.0, 49.0, 198.0));
    }

    #[test]
    fn picking_takes_exactly_the_count_of_distinct_cells() {
        let mut rng = WorldRng::from_seed(7);
        for (total, count) in [(30, 0), (30, 1), (30, 12), (30, 30), (1, 1)] {
            let picked = pick_cells(total, count, |bound| rng.range(0..=bound));
            assert_eq!(picked.len(), count as usize);
            assert!(picked.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(picked.iter().all(|cell| *cell < total));
        }
    }

    #[test]
    fn a_layout_refuses_too_many_gadgets_for_the_grid_or_the_cap() {
        let mut rng = WorldRng::from_seed(7);
        let center = Vec3::new(100.0, 50.0, 200.0);
        assert!(wave_layout(BOX, CELL, center, 0, 31, &mut rng).is_none());
        let big = Vec3::new(100.0, 100.0, 100.0);
        assert!(wave_layout(big, CELL, center, 0, MAX_WAVE_GADGETS + 1, &mut rng).is_none());

        let placed = wave_layout(BOX, CELL, center, 0, 30, &mut rng).unwrap();
        let mut cells: Vec<(i32, i32, i32)> = placed
            .iter()
            .map(|pos| (pos.x as i32, (pos.y * 3.0) as i32, pos.z as i32))
            .collect();
        cells.sort_unstable();
        cells.dedup();
        assert_eq!(cells.len(), 30);
    }
}
