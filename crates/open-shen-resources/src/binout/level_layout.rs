use open_shen_types::Vec3;
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;

/// `scene<N>_levelLayout.json`, official 3.4's `ConfigLevelLayout` and its key names.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LevelLayout {
    blocks: Vec<LevelBlock>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LevelBlock {
    min: Vec3,
    max: Vec3,
    level_areas: Vec<LevelArea>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LevelArea {
    level: u32,
    priority: u32,
    polygon_data: LevelAreaPolygon,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LevelAreaPolygon {
    min_area: Vec3,
    max_area: Vec3,
    #[serde(flatten)]
    shape: AreaPolygon,
}

impl LevelLayout {
    /// Official `findLevelAreaConfig`'s level: the top priority area holding `pos`, a tie higher.
    pub fn area_level(&self, pos: Vec3) -> Option<u32> {
        let blocks = self.blocks.iter().filter(|block| block.holds(pos));
        let areas = blocks.flat_map(|block| &block.level_areas);

        areas
            .filter(|area| area.polygon_data.holds(pos))
            .max_by_key(|area| (area.priority, area.level))
            .map(|area| area.level)
    }
}

impl LevelBlock {
    fn holds(&self, pos: Vec3) -> bool {
        plane_box_holds(self.min, self.max, pos)
    }
}

impl LevelAreaPolygon {
    fn holds(&self, pos: Vec3) -> bool {
        plane_box_holds(self.min_area, self.max_area, pos) && self.shape.contains(pos)
    }
}

fn plane_box_holds(min: Vec3, max: Vec3, pos: Vec3) -> bool {
    (min.x..=max.x).contains(&pos.x) && (min.z..=max.z).contains(&pos.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = r#"{
        "blocks": [
            {
                "min": {"x": 0.0, "y": -1000.0, "z": 0.0},
                "max": {"x": 100.0, "y": 1000.0, "z": 100.0},
                "levelAreas": [
                    {"id": 1, "level": 20, "priority": 100, "polygonAreaType": "OUTSIDE",
                        "polygonData": {"minArea": {"x": 0.0, "z": 0.0},
                        "maxArea": {"x": 60.0, "z": 60.0},
                        "roadPoints": [{"x": 0.0, "z": 0.0}, {"x": 60.0, "z": 0.0},
                            {"x": 60.0, "z": 60.0}, {"x": 0.0, "z": 60.0}]}},
                    {"id": 2, "level": 45,
                        "polygonData": {"minArea": {"x": 40.0, "z": 0.0},
                        "maxArea": {"x": 90.0, "z": 60.0},
                        "roadPoints": [{"x": 40.0, "z": 0.0}, {"x": 100.0, "z": 0.0},
                            {"x": 100.0, "z": 60.0}, {"x": 40.0, "z": 60.0}]}},
                    {"id": 3, "level": 30, "priority": 100,
                        "polygonData": {"minArea": {"x": 0.0, "z": 50.0},
                        "maxArea": {"x": 60.0, "z": 100.0},
                        "roadPoints": [{"x": 0.0, "z": 50.0}, {"x": 60.0, "z": 50.0},
                            {"x": 60.0, "z": 100.0}, {"x": 0.0, "z": 100.0}]}}
                ]
            },
            {"min": {"x": 100.0, "z": 0.0}, "max": {"x": 200.0, "z": 100.0}}
        ]
    }"#;

    fn layout() -> LevelLayout {
        serde_json::from_str(LAYOUT).unwrap()
    }

    #[test]
    fn a_level_layout_reads_3_4_keys_and_defaults_absent_ones_to_0() {
        let layout = layout();
        let [first, second] = &layout.blocks[..] else {
            panic!("two blocks expected");
        };

        assert_eq!(first.max, Vec3::new(100.0, 1000.0, 100.0));
        assert_eq!(first.level_areas.len(), 3);
        let unprioritised = &first.level_areas[1];
        assert_eq!((unprioritised.level, unprioritised.priority), (45, 0));
        let polygon = &unprioritised.polygon_data;
        assert_eq!(polygon.min_area, Vec3::new(40.0, 0.0, 0.0));
        assert_eq!(polygon.shape.road_points.len(), 4);
        assert_eq!(second.min, Vec3::new(100.0, 0.0, 0.0));
        assert!(second.level_areas.is_empty());
    }

    #[test]
    fn the_area_level_is_the_top_priority_area_holding_the_position() {
        let layout = layout();

        assert_eq!(layout.area_level(Vec3::new(50.0, 300.0, 10.0)), Some(20));
        assert_eq!(layout.area_level(Vec3::new(80.0, 0.0, 10.0)), Some(45));
        assert_eq!(layout.area_level(Vec3::new(10.0, 0.0, 90.0)), Some(30));
    }

    #[test]
    fn a_priority_tie_goes_to_the_higher_level() {
        let layout = layout();

        assert_eq!(layout.area_level(Vec3::new(10.0, 0.0, 55.0)), Some(30));
    }

    #[test]
    fn a_position_outside_the_block_or_the_area_box_has_no_area_level() {
        let layout = layout();

        assert_eq!(layout.area_level(Vec3::new(80.0, 0.0, 90.0)), None);
        assert_eq!(layout.area_level(Vec3::new(95.0, 0.0, 10.0)), None);
        assert_eq!(layout.area_level(Vec3::new(150.0, 0.0, 50.0)), None);
        assert_eq!(layout.area_level(Vec3::new(-5.0, 0.0, 10.0)), None);
        assert_eq!(LevelLayout::default().area_level(Vec3::ZERO), None);
    }
}
