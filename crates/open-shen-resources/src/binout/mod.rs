use open_shen_types::SceneId;

pub(crate) mod ability;
pub(crate) mod ability_group;
pub(crate) mod coop;
pub(crate) mod entity;
pub(crate) mod gadget;
pub(crate) mod global_combat;
pub(crate) mod level_entity;
pub(crate) mod level_layout;
pub(crate) mod quest;
pub(crate) mod scene_npc_born;
pub(crate) mod scene_point;
pub(crate) mod scene_point_array;
pub(crate) mod scene_route;
pub(crate) mod talent;
pub(crate) mod widget;
pub(crate) mod world_area;

/// The scene of `scene<N><suffix>`.
///
/// `N` must be canonical, or two files could name one scene.
pub(crate) fn scene_of_file(name: &str, suffix: &str) -> Option<SceneId> {
    let digits = name.strip_prefix("scene")?.strip_suffix(suffix)?;
    let scene: u32 = digits.parse().ok()?;

    (scene.to_string() == digits).then_some(SceneId(scene))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::WORLD_AREA_SUFFIX;

    #[test]
    fn the_scene_comes_from_the_file_name() {
        let point = |name| scene_of_file(name, "_point.json");
        assert_eq!(point("scene3_point.json"), Some(SceneId(3)));
        assert_eq!(point("scene20136_point.json"), Some(SceneId(20136)));
        assert_eq!(point("scene-1_point.json"), None);
        assert_eq!(point("scene03_point.json"), None);
        assert_eq!(point("scene+3_point.json"), None);
        assert_eq!(point("scene_point.json"), None);
        assert_eq!(point("10193557120176951771.json"), None);
    }

    #[test]
    fn the_scene_of_a_world_area_file_comes_from_its_name() {
        let area = |name| scene_of_file(name, WORLD_AREA_SUFFIX);
        assert_eq!(area("scene3_worldArea.json"), Some(SceneId(3)));
        assert_eq!(area("scene03_worldArea.json"), None);
        assert_eq!(area("scene3_WorldArea.json"), None);
        assert_eq!(area("scene3_point.json"), None);
    }
}
