use open_shen_types::Vec3;
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;
use crate::environment_zone::PlanePoint;

/// `Scripts/Scene/<N>/scene<N>_common_polygons.json` (official `ConfigCommonPolygon`), in order.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Vec<PolygonEntry>")]
pub struct CommonPolygons {
    pub polygons: Vec<CommonPolygon>,
}

#[derive(Debug)]
pub struct CommonPolygon {
    pub id: u32,
    pub kind: PolygonKind,
    pub shape: AreaPolygon,
    /// `bottom` to `top`, kept only with `isUseHeightBorder`.
    pub heights: Option<(f32, f32)>,
}

/// Official `PolygonType`; 7.2 files hold only `DeathZone`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolygonKind {
    DeathZone,
    Other,
}

impl CommonPolygon {
    /// Official `getPolygonIdByPos`'s test: the height border, then `isPointInsidePolygon`.
    pub fn contains(&self, pos: Vec3) -> bool {
        let in_heights = self
            .heights
            .is_none_or(|(bottom, top)| (bottom..=top).contains(&pos.y));

        in_heights && self.shape.contains(pos)
    }
}

/// `scene<N>_open_area.json`: `[{"x", "y"}]`, the plane the scene keeps players in.
#[derive(Debug, Default, Deserialize)]
#[serde(from = "Vec<PlanePoint>")]
pub struct SceneOpenArea(pub AreaPolygon);

impl From<Vec<PlanePoint>> for SceneOpenArea {
    fn from(points: Vec<PlanePoint>) -> Self {
        Self(PlanePoint::polygon(&points))
    }
}

impl SceneOpenArea {
    /// Official `isInSceneOpenArea`: an empty file holds everything.
    pub fn contains(&self, pos: Vec3) -> bool {
        self.0.road_points.is_empty() || self.0.contains(pos)
    }
}

/// `{"polygonId": 330301, "polygonType": "DeathZone", "points": [{"x", "y"}], "top": 162.0}`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PolygonEntry {
    polygon_id: u32,
    polygon_type: String,
    points: Vec<PlanePoint>,
    is_use_height_border: bool,
    bottom: f32,
    top: f32,
}

impl From<Vec<PolygonEntry>> for CommonPolygons {
    fn from(entries: Vec<PolygonEntry>) -> Self {
        let polygons = entries.into_iter().map(|entry| CommonPolygon {
            id: entry.polygon_id,
            kind: match entry.polygon_type.as_str() {
                "DeathZone" => PolygonKind::DeathZone,
                _ => PolygonKind::Other,
            },
            shape: PlanePoint::polygon(&entry.points),
            heights: entry
                .is_use_height_border
                .then_some((entry.bottom, entry.top)),
        });

        Self {
            polygons: polygons.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"[
        {"polygonId": 330301, "polygonType": "DeathZone", "isUseHeightBorder": true,
            "bottom": 30.0, "top": 162.0, "points": [{"x": 0, "y": 0}, {"x": 10, "y": 0},
            {"x": 10, "y": 10}, {"x": 0, "y": 10}]},
        {"polygonId": 330302, "polygonType": "DeathZone", "points": [{"x": 0, "y": 0},
            {"x": 10, "y": 0}, {"x": 10, "y": 10}]},
        {"polygonId": 9, "polygonType": "SomethingNew", "points": []}
    ]"#;

    #[test]
    fn common_polygons_read_each_polygon_with_its_height_border() {
        let file: CommonPolygons = serde_json::from_str(FILE).unwrap();
        let [bordered, open, other] = &file.polygons[..] else {
            panic!("three polygons expected");
        };

        assert_eq!(
            (bordered.id, bordered.kind),
            (330301, PolygonKind::DeathZone)
        );
        assert_eq!(bordered.heights, Some((30.0, 162.0)));
        assert_eq!(bordered.shape.road_points[2], Vec3::new(10.0, 0.0, 10.0));
        assert_eq!(open.heights, None);
        assert_eq!(other.kind, PolygonKind::Other);
    }

    #[test]
    fn an_open_area_holds_what_its_plane_polygon_holds_and_an_empty_one_everything() {
        let square =
            r#"[{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10}, {"x": 0, "y": 10}]"#;
        let area: SceneOpenArea = serde_json::from_str(square).unwrap();
        let empty: SceneOpenArea = serde_json::from_str("[]").unwrap();

        assert!(area.contains(Vec3::new(5.0, 900.0, 5.0)));
        assert!(!area.contains(Vec3::new(5.0, 0.0, 15.0)));
        assert!(empty.contains(Vec3::new(5.0, 0.0, 15.0)));
    }

    #[test]
    fn a_bordered_polygon_holds_a_position_only_inside_its_heights() {
        let file: CommonPolygons = serde_json::from_str(FILE).unwrap();
        let bordered = &file.polygons[0];

        assert!(bordered.contains(Vec3::new(5.0, 100.0, 5.0)));
        assert!(!bordered.contains(Vec3::new(5.0, 200.0, 5.0)));
        assert!(!bordered.contains(Vec3::new(15.0, 100.0, 5.0)));
        assert!(file.polygons[1].contains(Vec3::new(8.0, -500.0, 1.0)));
    }
}
