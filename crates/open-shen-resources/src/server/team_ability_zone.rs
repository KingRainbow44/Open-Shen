use std::collections::HashMap;

use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::binout::world_area::AreaPolygon;
use crate::error::PackError;

/// `{"abilityName", "sceneId", "bottom", "top", "points": [{"x", "y"}]}`; several rows per name.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TeamAbilityZoneRow {
    pub ability_name: String,
    pub scene_id: SceneId,
    pub bottom: f32,
    pub top: f32,
    pub points: Vec<ZonePoint>,
}

/// A map point; its `y` is the world's z.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZonePoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug)]
struct TeamAbilityZone {
    ability_name: String,
    shape: AreaPolygon,
    bottom: f32,
    top: f32,
}

/// `Server/TeamAbilityZone.json`: where the team entity holds an ability by position (045).
#[derive(Debug, Default)]
pub struct TeamAbilityZones {
    by_scene: HashMap<SceneId, Vec<TeamAbilityZone>>,
}

impl TeamAbilityZones {
    /// A blank name or a `bottom` above `top` fails the load.
    pub fn from_rows(path: &str, rows: Vec<TeamAbilityZoneRow>) -> Result<Self, PackError> {
        let mut by_scene: HashMap<SceneId, Vec<TeamAbilityZone>> = HashMap::new();
        for (row, zone) in rows.into_iter().enumerate() {
            let invalid = |message: String| PackError::Invalid {
                path: path.to_owned(),
                row,
                message,
            };
            if zone.ability_name.trim().is_empty() {
                return Err(invalid("blank ability name".to_owned()));
            }
            if zone.bottom > zone.top {
                let (bottom, top) = (zone.bottom, zone.top);
                return Err(invalid(format!("bottom {bottom} is above top {top}")));
            }

            let road_points = zone
                .points
                .iter()
                .map(|point| Vec3::new(point.x, 0.0, point.y));
            by_scene
                .entry(zone.scene_id)
                .or_default()
                .push(TeamAbilityZone {
                    ability_name: zone.ability_name,
                    shape: AreaPolygon {
                        road_points: road_points.collect(),
                    },
                    bottom: zone.bottom,
                    top: zone.top,
                });
        }

        Ok(Self { by_scene })
    }

    /// The names whose outline holds `pos` on x and z between its `bottom` and `top`, each once.
    pub fn abilities_at(&self, scene: SceneId, pos: Vec3) -> Vec<&str> {
        let Some(zones) = self.by_scene.get(&scene) else {
            return Vec::new();
        };

        let mut names: Vec<&str> = Vec::new();
        for zone in zones {
            let name = zone.ability_name.as_str();
            let in_band = (zone.bottom..=zone.top).contains(&pos.y);
            if in_band && !names.contains(&name) && zone.shape.contains(pos) {
                names.push(name);
            }
        }

        names
    }

    /// Whether some zone of `scene` gives `ability`.
    pub fn places(&self, scene: SceneId, ability: &str) -> bool {
        self.by_scene
            .get(&scene)
            .is_some_and(|zones| zones.iter().any(|zone| zone.ability_name == ability))
    }

    pub fn len(&self) -> usize {
        self.by_scene.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_scene.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/TeamAbilityZone.json";
    const SQUARE: &str = r#"[{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10},
        {"x": 0, "y": 10}]"#;

    fn zones(json: &str) -> Result<TeamAbilityZones, PackError> {
        TeamAbilityZones::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    fn zone(name: &str, scene: u32, points: &str) -> String {
        format!(
            r#"{{"abilityName": "{name}", "sceneId": {scene}, "bottom": 100.0,
                "top": 200.0, "points": {points}}}"#
        )
    }

    #[test]
    fn a_zone_holds_a_point_inside_its_outline_and_height_band() {
        let zones = zones(&format!("[{}]", zone("Frigid_Lv2", 3, SQUARE))).unwrap();

        let at = |x, y, z| zones.abilities_at(SceneId(3), Vec3::new(x, y, z));
        assert_eq!(at(5.0, 150.0, 5.0), ["Frigid_Lv2"]);
        assert!(at(15.0, 150.0, 5.0).is_empty());
        assert!(at(5.0, 150.0, 15.0).is_empty());
        assert!(at(5.0, 201.0, 5.0).is_empty());
        assert!(at(5.0, 99.0, 5.0).is_empty());
        assert!(
            zones
                .abilities_at(SceneId(4), Vec3::new(5.0, 150.0, 5.0))
                .is_empty()
        );
    }

    #[test]
    fn overlapping_zones_give_each_name_once_in_file_order() {
        let shifted = r#"[{"x": 5, "y": 5}, {"x": 20, "y": 5}, {"x": 20, "y": 20}]"#;
        let json = format!(
            "[{}, {}, {}]",
            zone("Frigid_Lv3", 3, SQUARE),
            zone("WarmArea", 3, SQUARE),
            zone("Frigid_Lv3", 3, shifted)
        );
        let zones = zones(&json).unwrap();

        let names = zones.abilities_at(SceneId(3), Vec3::new(9.0, 150.0, 6.0));

        assert_eq!(names, ["Frigid_Lv3", "WarmArea"]);
        assert_eq!(zones.len(), 3);
    }

    #[test]
    fn a_scene_places_only_the_abilities_its_own_zones_name() {
        let json = format!(
            "[{}, {}]",
            zone("Frigid_Lv3", 3, SQUARE),
            zone("WarmArea", 4, SQUARE)
        );
        let zones = zones(&json).unwrap();

        assert!(zones.places(SceneId(3), "Frigid_Lv3"));
        assert!(!zones.places(SceneId(3), "WarmArea"));
        assert!(!zones.places(SceneId(5), "Frigid_Lv3"));
    }

    #[test]
    fn an_outline_under_three_points_holds_nothing() {
        let point = r#"[{"x": 5, "y": 5}]"#;
        let line = r#"[{"x": 0, "y": 5}, {"x": 10, "y": 5}]"#;
        let json = format!("[{}, {}]", zone("One", 3, point), zone("Two", 3, line));
        let zones = zones(&json).unwrap();

        assert!(
            zones
                .abilities_at(SceneId(3), Vec3::new(5.0, 150.0, 5.0))
                .is_empty()
        );
    }

    #[test]
    fn a_blank_name_or_a_bottom_above_the_top_fails_the_load() {
        let blank = format!("[{}]", zone("", 3, SQUARE));
        let upside_down = r#"[{"abilityName": "A", "sceneId": 3, "bottom": 2.0, "top": 1.0,
            "points": []}]"#;

        assert_eq!(
            zones(&blank).unwrap_err().to_string(),
            "Server/TeamAbilityZone.json: row 0: blank ability name"
        );
        assert_eq!(
            zones(upside_down).unwrap_err().to_string(),
            "Server/TeamAbilityZone.json: row 0: bottom 2 is above top 1"
        );
    }

    #[test]
    fn a_misspelt_field_or_a_missing_band_is_refused() {
        let typo = r#"[{"abilityName": "A", "sceneId": 3, "bottom": 1.0, "top": 2.0,
            "point": []}]"#;
        let no_top = r#"[{"abilityName": "A", "sceneId": 3, "bottom": 1.0, "points": []}]"#;
        let point_typo = r#"[{"abilityName": "A", "sceneId": 3, "bottom": 1.0, "top": 2.0,
            "points": [{"x": 1, "z": 2}]}]"#;

        for json in [typo, no_top, point_typo] {
            assert!(serde_json::from_str::<Vec<TeamAbilityZoneRow>>(json).is_err());
        }
    }
}
