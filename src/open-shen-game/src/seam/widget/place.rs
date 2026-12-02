//! The player's place official `WidgetBase::checkIsWidgetActive` reads, for feature-widget.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::active::WidgetPlace;
use open_shen_types::{ConfigId, GroupId, SceneId};
use open_shen_world_group::group::FromGroup;
use open_shen_world_group::region::RegionMembers;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::WorldState;

/// `None` while the player stands in no scene, as official's null current scene.
pub(super) fn widget_place(world: &World, player: Entity) -> Option<WidgetPlace> {
    let presence = world.get::<ScenePresence>(player)?;
    let uid = world.get::<PlayerUid>(player)?.0;

    Some(WidgetPlace {
        own_scene: world.resource::<WorldState>().owner == uid,
        scene: presence.scene_id,
        city: city(world, player, presence.scene_id),
        started_galleries: started_galleries(world, presence.scene),
        regions: regions(world, player),
    })
}

/// Official `getCurCityId`: the city listing the current level 1 area, else 0.
#[cfg(feature = "feature-exploration")]
fn city(world: &World, player: Entity, scene: SceneId) -> u32 {
    use open_shen_feature_exploration::city::city_of_area;
    use open_shen_world_scene::area::CurrentArea;

    let current = world.get::<CurrentArea>(player);
    let Some(area) = current.filter(|area| area.scene == scene) else {
        return 0;
    };

    let data = &world.resource::<GameData>().0;
    city_of_area(data, area.level1.0).map_or(0, |city| city.0)
}

#[cfg(not(feature = "feature-exploration"))]
fn city(_: &World, _: Entity, _: SceneId) -> u32 {
    0
}

/// Official `player_in_region_set_`: the regions holding the current avatar.
fn regions(world: &World, player: Entity) -> BTreeSet<(GroupId, ConfigId)> {
    let Some(avatar) = current_avatar(world, player) else {
        return BTreeSet::new();
    };
    let Some(mut regions) = world.try_query::<(&RegionMembers, &FromGroup)>() else {
        return BTreeSet::new();
    };

    let holding = regions
        .iter(world)
        .filter(|(members, _)| members.iter().any(|member| member == avatar));
    holding
        .map(|(_, from)| (from.group_id, from.config_id))
        .collect()
}

/// Official `getAllStartedGalleryIdSet` of the scene.
#[cfg(feature = "world-play")]
fn started_galleries(world: &World, scene: Entity) -> BTreeSet<u32> {
    use open_shen_world_play::{Gallery, SceneGalleries};

    let Some(galleries) = world.get::<SceneGalleries>(scene) else {
        return BTreeSet::new();
    };
    let started = galleries.0.iter().filter(|(_, gallery)| {
        world
            .get::<Gallery>(**gallery)
            .is_some_and(|held| held.stage.is_running())
    });
    started.map(|(id, _)| id.0).collect()
}

#[cfg(not(feature = "world-play"))]
fn started_galleries(_: &World, _: Entity) -> BTreeSet<u32> {
    BTreeSet::new()
}
