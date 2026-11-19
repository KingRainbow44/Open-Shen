use std::collections::BTreeMap;

use open_shen_types::{Vec2, Vec3};
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;

/// `Scripts/Scene/<N>/scene<N>_weather_areas.json`, keyed by `area_id`, a row's `weatherAreaId`.
#[derive(Debug, Default, Deserialize)]
#[serde(try_from = "Vec<WeatherAreaEntry>")]
pub struct WeatherAreaShapes {
    pub areas: BTreeMap<u32, WeatherAreaShape>,
}

#[derive(Debug, Default)]
pub struct WeatherAreaShape {
    pub polygon: AreaPolygon,
    pub is_accurate_border: bool,
    pub is_use_height_border: bool,
    pub top: f32,
    pub bottom: f32,
}

impl WeatherAreaShape {
    /// Official `isGridIntersectLineSegment` against each edge: the cell is one of the border's.
    pub fn touches_cell(&self, low: Vec2, high: Vec2) -> bool {
        let points = &self.polygon.road_points;
        let corner = |x: f32, z: f32| Vec2::new(x, z);
        let diagonals = [(low, high), (corner(low.x, high.y), corner(high.x, low.y))];
        (0..points.len()).any(|index| {
            let a = points[index];
            let b = points[(index + 1) % points.len()];
            let (a, b) = (corner(a.x, a.z), corner(b.x, b.z));

            // Official floods out from the edge, so a far cell on the edge's line never counts.
            let apart = a.x.max(b.x) < low.x
                || a.x.min(b.x) > high.x
                || a.y.max(b.y) < low.y
                || a.y.min(b.y) > high.y;
            !apart
                && (in_box(low, high, a)
                    || in_box(low, high, b)
                    || diagonals
                        .iter()
                        .any(|&(from, to)| segments_meet(from, to, a, b)))
        })
    }

    /// Always without `isUseHeightBorder`; with it, `bottom` to `top`, both inclusive.
    pub fn holds_height(&self, y: f32) -> bool {
        !self.is_use_height_border || (self.bottom..=self.top).contains(&y)
    }
}

/// Official `sign`: zero within `f32::EPSILON`.
fn sign(value: f32) -> i8 {
    if value < -f32::EPSILON {
        -1
    } else {
        i8::from(value > f32::EPSILON)
    }
}

/// Official `isPointInsideGrid`, edges included.
fn in_box(low: Vec2, high: Vec2, point: Vec2) -> bool {
    sign(low.x - point.x) <= 0
        && sign(point.x - high.x) <= 0
        && sign(low.y - point.y) <= 0
        && sign(point.y - high.y) <= 0
}

/// Official `isSegmentIntersect`; collinear segments always meet, as there.
fn segments_meet(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> bool {
    straddles(p1, p2, q1, q2) && straddles(q1, q2, p1, p2)
}

/// Official `isInSegmentDifferentSide`: `q1` and `q2` lie apart across, or on, the line `p1 p2`.
fn straddles(p1: Vec2, p2: Vec2, q1: Vec2, q2: Vec2) -> bool {
    let cross = |from: Vec2| (p1.x - from.x) * (p2.y - from.y) - (p1.y - from.y) * (p2.x - from.x);
    let (side1, side2) = (sign(cross(q1)), sign(cross(q2)));
    side1 == 0 || side2 == 0 || side1 != side2
}

/// `[{"area_id", "points": [{"x", "y"}], "isAccurateBorder", ...}]`; a point's `y` is world z.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WeatherAreaEntry {
    #[serde(rename = "area_id")]
    area_id: u32,
    points: Vec<Vec2>,
    is_accurate_border: bool,
    is_use_height_border: bool,
    top: f32,
    bottom: f32,
}

impl TryFrom<Vec<WeatherAreaEntry>> for WeatherAreaShapes {
    type Error = String;

    fn try_from(entries: Vec<WeatherAreaEntry>) -> Result<Self, Self::Error> {
        let mut areas = BTreeMap::new();
        for entry in entries {
            let road_points = entry
                .points
                .iter()
                .map(|point| Vec3::new(point.x, 0.0, point.y))
                .collect();
            let shape = WeatherAreaShape {
                polygon: AreaPolygon { road_points },
                is_accurate_border: entry.is_accurate_border,
                is_use_height_border: entry.is_use_height_border,
                top: entry.top,
                bottom: entry.bottom,
            };
            if areas.insert(entry.area_id, shape).is_some() {
                return Err(format!("weather area {} twice", entry.area_id));
            }
        }
        Ok(Self { areas })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREAS: &str = r#"[
        {"area_id": 1001, "points": [{"x": 0.0, "y": 0.0}, {"x": 100.0}, {"x": 100.0, "y": 100.0},
                                     {"y": 100.0}]},
        {"area_id": 7, "points": [{"x": -5.0, "y": 1.5}], "isAccurateBorder": true,
         "isUseHeightBorder": true, "top": 300.5, "bottom": -20.0}
    ]"#;

    fn square() -> WeatherAreaShape {
        let mut shapes: WeatherAreaShapes = serde_json::from_str(AREAS).unwrap();
        shapes.areas.remove(&1001).unwrap()
    }

    #[test]
    fn weather_areas_read_each_area_by_id_with_points_on_x_and_z() {
        let shapes: WeatherAreaShapes = serde_json::from_str(AREAS).unwrap();

        assert_eq!(shapes.areas.keys().copied().collect::<Vec<_>>(), [7, 1001]);
        let square = &shapes.areas[&1001];
        assert_eq!(square.polygon.road_points.len(), 4);
        assert_eq!(square.polygon.road_points[2], Vec3::new(100.0, 0.0, 100.0));
        assert!(!square.is_accurate_border && !square.is_use_height_border);
        let tall = &shapes.areas[&7];
        assert_eq!(tall.polygon.road_points, [Vec3::new(-5.0, 0.0, 1.5)]);
        assert!(tall.is_accurate_border && tall.is_use_height_border);
        assert_eq!((tall.bottom, tall.top), (-20.0, 300.5));
    }

    #[test]
    fn an_area_id_twice_in_one_file_fails_its_read() {
        let twice = r#"[{"area_id": 4}, {"area_id": 4}]"#;

        let error = serde_json::from_str::<WeatherAreaShapes>(twice).unwrap_err();

        assert!(error.to_string().contains("weather area 4"), "{error}");
    }

    #[test]
    fn a_cell_an_edge_crosses_or_touches_is_a_border_cell() {
        let square = square();
        let cell = |x: f32, z: f32| (Vec2::new(x, z), Vec2::new(x + 20.0, z + 20.0));

        let (low, high) = cell(90.0, 40.0);
        assert!(square.touches_cell(low, high));
        let (low, high) = cell(100.0, 40.0);
        assert!(square.touches_cell(low, high));
        let (low, high) = cell(-10.0, -10.0);
        assert!(square.touches_cell(low, high));
        let (low, high) = cell(40.0, 40.0);
        assert!(!square.touches_cell(low, high));
        let (low, high) = cell(140.0, 40.0);
        assert!(!square.touches_cell(low, high));
    }

    #[test]
    fn a_far_cell_whose_diagonal_lies_on_an_edge_line_is_not_a_border_cell() {
        let triangle = [(0.0, 0.0), (100.0, 100.0), (100.0, 0.0)];
        let road_points = triangle.map(|(x, z)| Vec3::new(x, 0.0, z)).to_vec();
        let shape = WeatherAreaShape {
            polygon: AreaPolygon { road_points },
            ..WeatherAreaShape::default()
        };

        assert!(!shape.touches_cell(Vec2::new(-50.0, -50.0), Vec2::new(-30.0, -30.0)));
        assert!(shape.touches_cell(Vec2::new(40.0, 40.0), Vec2::new(60.0, 60.0)));
    }

    #[test]
    fn a_height_border_holds_bottom_to_top_inclusive() {
        let shapes: WeatherAreaShapes = serde_json::from_str(AREAS).unwrap();
        let tall = &shapes.areas[&7];

        assert!(tall.holds_height(-20.0));
        assert!(tall.holds_height(300.5));
        assert!(!tall.holds_height(300.6));
        assert!(!tall.holds_height(-20.1));
    }
}
