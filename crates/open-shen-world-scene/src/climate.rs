use open_shen_ecs::prelude::*;
use open_shen_types::SceneId;

use crate::error::SceneError;
use crate::weather::{scene_weather_areas, store_weather_areas};

/// Official `getClimateTypeByClimateAreaId`: 0 for area 0, a closed area or one with no config.
pub fn climate_area_type(world: &World, scene: SceneId, area: u32) -> u32 {
    let areas = scene_weather_areas(world, scene);
    if area == 0 || areas.closed_climates.contains(&area) {
        return 0;
    }
    if let Some(&changed) = areas.climate_types.get(&area) {
        return changed;
    }
    config_type(world, scene, area).unwrap_or(0)
}

/// Official `modifyClimateAreaType`: type 0 closes the area; players' climate meters are not built.
pub fn modify_climate_area(
    world: &mut World,
    scene: SceneId,
    area: u32,
    climate_type: u32,
) -> Result<(), SceneError> {
    if config_type(world, scene, area).is_none() {
        return Err(SceneError::UnknownClimateArea { scene, area });
    }

    let mut areas = scene_weather_areas(world, scene);
    if climate_type == 0 {
        areas.climate_types.remove(&area);
        areas.closed_climates.insert(area);
    } else {
        areas.climate_types.insert(area, climate_type);
        areas.closed_climates.remove(&area);
    }
    store_weather_areas(world, scene, areas);

    Ok(())
}

/// Official `findClimateAreaConfig`.
fn config_type(world: &World, scene: SceneId, area: u32) -> Option<u32> {
    let tables = world.resource::<GameData>().0.scene();
    tables.climate_areas.get(&scene)?.areas.get(&area).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::SceneKind;
    use crate::testing;
    use crate::world::owned_world;

    const SCENE_3: SceneId = SceneId(3);
    const COLD: u32 = 1;
    const HOT_MONSTER: u32 = 4;

    #[test]
    fn an_area_reads_its_config_type_until_changed_or_closed() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let area = testing::CLIMATE_AREA;
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), COLD);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 0), 0);
        assert_eq!(climate_area_type(&harness.world, SCENE_3, 99), 0);

        modify_climate_area(&mut harness.world, SCENE_3, area, HOT_MONSTER).unwrap();
        assert_eq!(
            climate_area_type(&harness.world, SCENE_3, area),
            HOT_MONSTER
        );
        modify_climate_area(&mut harness.world, SCENE_3, area, 0).unwrap();
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), 0);
        let stored = owned_world(&harness.world).unwrap().scenes[&SCENE_3]
            .weather_areas
            .clone()
            .unwrap();
        assert!(stored.climate_types.is_empty());
        assert_eq!(stored.closed_climates, [area].into());

        modify_climate_area(&mut harness.world, SCENE_3, area, COLD).unwrap();
        assert_eq!(climate_area_type(&harness.world, SCENE_3, area), COLD);
    }

    #[test]
    fn an_area_with_no_config_is_refused() {
        let mut harness = testing::harness();
        harness.entered_owner();

        let refused = modify_climate_area(&mut harness.world, SCENE_3, 99, COLD);

        assert!(matches!(
            refused,
            Err(SceneError::UnknownClimateArea { .. })
        ));
        let stored = &owned_world(&harness.world).unwrap().scenes;
        assert!(
            stored
                .get(&SCENE_3)
                .is_none_or(|scene| scene.weather_areas.is_none())
        );
    }

    #[test]
    fn a_dungeons_climate_lives_on_its_scene() {
        let mut harness = testing::harness();
        harness.entered_owner();
        harness.scene(testing::DUNGEON, SceneKind::Dungeon);
        let area = testing::DUNGEON_CLIMATE_AREA;

        modify_climate_area(&mut harness.world, testing::DUNGEON, area, 0).unwrap();

        assert_eq!(climate_area_type(&harness.world, testing::DUNGEON, area), 0);
        let owned = owned_world(&harness.world).unwrap();
        let record = owned.scenes.get(&testing::DUNGEON);
        assert!(record.is_none_or(|scene| scene.weather_areas.is_none()));
    }
}
