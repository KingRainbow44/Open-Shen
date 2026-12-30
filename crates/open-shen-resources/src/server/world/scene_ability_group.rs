use std::collections::HashMap;

use open_shen_types::{SceneId, Vec3};
use serde::Deserialize;

use crate::binout::scene::world_area::AreaPolygon;
use crate::error::PackError;
use crate::server::world::team_ability_zone::ZonePoint;

/// `{"sceneId", "teamAbilityGroupList", "avatarAbilityGroupList", "outline"}`.
///
/// Several rows per scene. A list may be left out, not both.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneAbilityGroupRow {
    pub scene_id: SceneId,
    #[serde(default)]
    pub team_ability_group_list: Vec<String>,
    #[serde(default)]
    pub avatar_ability_group_list: Vec<String>,
    /// Without one the row holds in the whole scene.
    #[serde(default)]
    pub outline: Option<GroupOutline>,
}

/// `{"bottom", "top", "points": [{"x", "y"}]}`, a point's `y` the world's z.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupOutline {
    pub bottom: f32,
    pub top: f32,
    pub points: Vec<ZonePoint>,
}

/// The ability groups a scene lends a player inside `outline`.
#[derive(Debug)]
pub struct SceneAbilityGroup {
    pub team: Vec<String>,
    pub avatars: Vec<String>,
    outline: Option<Outline>,
}

#[derive(Debug)]
struct Outline {
    shape: AreaPolygon,
    bottom: f32,
    top: f32,
}

impl SceneAbilityGroup {
    pub fn holds(&self, pos: Vec3) -> bool {
        self.outline.as_ref().is_none_or(|outline| {
            (outline.bottom..=outline.top).contains(&pos.y) && outline.shape.contains(pos)
        })
    }
}

/// `Server/SceneAbilityGroup.json`: the ability groups held in scenes without world areas.
#[derive(Debug, Default)]
pub struct SceneAbilityGroups {
    by_scene: HashMap<SceneId, Vec<SceneAbilityGroup>>,
}

impl SceneAbilityGroups {
    /// A row naming no group, a blank name or an outline holding nothing fails the load.
    pub fn from_rows(path: &str, rows: Vec<SceneAbilityGroupRow>) -> Result<Self, PackError> {
        let mut by_scene: HashMap<SceneId, Vec<SceneAbilityGroup>> = HashMap::new();
        for (row, groups) in rows.into_iter().enumerate() {
            let invalid =
                |message: String| PackError::Invalid { path: path.to_owned(), row, message };
            let (team, avatars) = (
                groups.team_ability_group_list,
                groups.avatar_ability_group_list,
            );
            if team.is_empty() && avatars.is_empty() {
                return Err(invalid("no ability group".to_owned()));
            }

            if team
                .iter()
                .chain(&avatars)
                .any(|name| name.trim().is_empty())
            {
                return Err(invalid("blank ability group name".to_owned()));
            }

            let outline = groups
                .outline
                .map(Outline::from_row)
                .transpose()
                .map_err(invalid)?;
            by_scene
                .entry(groups.scene_id)
                .or_default()
                .push(SceneAbilityGroup { team, avatars, outline });
        }

        Ok(Self { by_scene })
    }

    /// The scene's rows in file order.
    pub fn of_scene(&self, scene: SceneId) -> &[SceneAbilityGroup] {
        self.by_scene.get(&scene).map_or(&[], Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.by_scene.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_scene.is_empty()
    }
}

impl Outline {
    fn from_row(row: GroupOutline) -> Result<Self, String> {
        let GroupOutline { bottom, top, points } = row;
        if bottom > top {
            return Err(format!("bottom {bottom} is above top {top}"));
        }

        if points.len() < 3 {
            return Err(format!("an outline of {} points", points.len()));
        }

        let road_points = points
            .iter()
            .map(|point| Vec3::new(point.x, 0.0, point.y))
            .collect();

        Ok(Self { shape: AreaPolygon { road_points }, bottom, top })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str = "Server/SceneAbilityGroup.json";

    fn groups(json: &str) -> Result<SceneAbilityGroups, PackError> {
        SceneAbilityGroups::from_rows(PATH, serde_json::from_str(json).unwrap())
    }

    #[test]
    fn a_row_without_an_outline_holds_in_its_whole_scene_only() {
        let groups = groups(
            r#"[{"sceneId": 20274, "teamAbilityGroupList": ["Phlogiston"]},
                {"sceneId": 20186, "teamAbilityGroupList": ["Dive"],
                 "avatarAbilityGroupList": ["Dive_Avatar"]}]"#,
        )
        .unwrap();

        let [row] = groups.of_scene(SceneId(20274)) else {
            panic!("one row");
        };
        assert_eq!(row.team, ["Phlogiston"]);
        assert!(row.avatars.is_empty());
        assert!(row.holds(Vec3::new(9999.0, -9999.0, 9999.0)));
        assert_eq!(groups.of_scene(SceneId(20186))[0].avatars, ["Dive_Avatar"]);
        assert!(groups.of_scene(SceneId(3)).is_empty());
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn an_outline_holds_a_point_inside_it_between_its_bottom_and_top() {
        let groups = groups(
            r#"[{"sceneId": 20374, "teamAbilityGroupList": ["Phlogiston"], "outline":
                {"bottom": 0.0, "top": 10.0, "points":
                 [{"x": 0, "y": 20}, {"x": 5, "y": 20}, {"x": 5, "y": 30}, {"x": 0, "y": 30}]}}]"#,
        )
        .unwrap();

        let row = &groups.of_scene(SceneId(20374))[0];
        assert!(row.holds(Vec3::new(2.0, 5.0, 25.0)));
        assert!(!row.holds(Vec3::new(2.0, 11.0, 25.0)));
        assert!(!row.holds(Vec3::new(25.0, 5.0, 2.0)));
    }

    #[test]
    fn a_row_that_could_hold_nothing_fails_the_load() {
        let error = |json| groups(json).unwrap_err().to_string();

        assert_eq!(
            error(r#"[{"sceneId": 20274}]"#),
            "Server/SceneAbilityGroup.json: row 0: no ability group"
        );
        assert_eq!(
            error(r#"[{"sceneId": 20274, "avatarAbilityGroupList": [" "]}]"#),
            "Server/SceneAbilityGroup.json: row 0: blank ability group name"
        );
        assert_eq!(
            error(
                r#"[{"sceneId": 20274, "teamAbilityGroupList": ["A"],
                     "outline": {"bottom": 2.0, "top": 1.0, "points": []}}]"#
            ),
            "Server/SceneAbilityGroup.json: row 0: bottom 2 is above top 1"
        );
        assert_eq!(
            error(
                r#"[{"sceneId": 20274, "teamAbilityGroupList": ["A"],
                     "outline": {"bottom": 1.0, "top": 2.0, "points": [{"x": 1, "y": 1}]}}]"#
            ),
            "Server/SceneAbilityGroup.json: row 0: an outline of 1 points"
        );
    }

    #[test]
    fn a_misspelt_field_is_refused() {
        let json = r#"[{"sceneId": 20274, "teamAbilityGroups": ["A"]}]"#;

        assert!(serde_json::from_str::<Vec<SceneAbilityGroupRow>>(json).is_err());
    }
}
