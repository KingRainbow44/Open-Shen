use open_shen_types::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell {
    pub x: i32,
    pub z: i32,
}

/// Inclusive on both corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRect {
    pub min: Cell,
    pub max: Cell,
}

/// floor((pos - origin) / width) on x and z; y is ignored, as the official `posToCoordinate`.
pub fn cell_of(pos: Vec3, origin: Vec2, width: u32) -> Cell {
    let width = width.max(1) as f32;
    let axis = |at: f32, from: f32| ((at - from) / width).floor() as i32;
    Cell {
        x: axis(pos.x, origin.x),
        z: axis(pos.z, origin.y),
    }
}

impl CellRect {
    pub fn around(center: Cell, radius: i32) -> Self {
        Self {
            min: Cell {
                x: center.x.saturating_sub(radius),
                z: center.z.saturating_sub(radius),
            },
            max: Cell {
                x: center.x.saturating_add(radius),
                z: center.z.saturating_add(radius),
            },
        }
    }

    pub fn contains(&self, cell: Cell) -> bool {
        (self.min.x..=self.max.x).contains(&cell.x) && (self.min.z..=self.max.z).contains(&cell.z)
    }

    /// Row-major, x inner.
    pub fn cells(&self) -> impl Iterator<Item = Cell> {
        let (min, max) = (self.min, self.max);
        (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| Cell { x, z }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_of_floors_negative_coordinates() {
        let origin = Vec2::new(-100.0, 50.0);
        assert_eq!(
            cell_of(Vec3::new(-100.0, 900.0, 50.0), origin, 20),
            Cell { x: 0, z: 0 }
        );
        assert_eq!(
            cell_of(Vec3::new(-100.5, 0.0, 49.0), origin, 20),
            Cell { x: -1, z: -1 }
        );
        assert_eq!(
            cell_of(Vec3::new(-60.0, 0.0, 89.9), origin, 20),
            Cell { x: 2, z: 1 }
        );
        assert_eq!(
            cell_of(Vec3::new(-141.0, 0.0, 10.0), origin, 20),
            Cell { x: -3, z: -2 }
        );
    }

    #[test]
    fn rect_around_spans_twice_the_radius_plus_one() {
        let rect = CellRect::around(Cell { x: 3, z: -2 }, 2);
        assert_eq!(rect.cells().count(), 25);
        assert!(rect.contains(Cell { x: 1, z: -4 }));
        assert!(rect.contains(Cell { x: 5, z: 0 }));
        assert!(!rect.contains(Cell { x: 6, z: 0 }));
        assert!(!rect.contains(Cell { x: 3, z: -5 }));
        let first: Vec<Cell> = rect.cells().take(2).collect();
        assert_eq!(first, [Cell { x: 1, z: -4 }, Cell { x: 2, z: -4 }]);
    }
}
