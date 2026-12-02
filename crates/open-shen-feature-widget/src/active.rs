//! Official `WidgetBase::checkIsWidgetActive`: where an activity widget may be used.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ResourcePack, WidgetActive, WidgetBusinessType};
use open_shen_types::{ConfigId, GroupId, ItemId, SceneId};

/// The player's place as `checkIsWidgetActive` reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WidgetPlace {
    /// The scene's owner is the player.
    pub own_scene: bool,
    pub scene: SceneId,
    /// Official `getCurCityId`: 0 outside any city.
    pub city: u32,
    pub started_galleries: BTreeSet<u32>,
    /// The regions holding the current avatar, as group and config.
    pub regions: BTreeSet<(GroupId, ConfigId)>,
}

/// The seam installs the world's read; until then no player has a place.
#[derive(Resource, Clone, Copy)]
pub struct WidgetPlaceRead(pub fn(&World, Entity) -> Option<WidgetPlace>);

impl Default for WidgetPlaceRead {
    fn default() -> Self {
        Self(|_, _| None)
    }
}

/// A resident widget always is; an activity one needs its active row and a matching place.
pub fn is_active(world: &World, player: Entity, data: &ResourcePack, material: ItemId) -> bool {
    let Some(row) = data.widget().widget(material) else {
        return false;
    };
    if row.business_type == WidgetBusinessType::Resident {
        return true;
    }

    let read = world
        .get_resource::<WidgetPlaceRead>()
        .copied()
        .unwrap_or_default();
    let place = (read.0)(world, player);
    let active = data.widget().active(material);
    active
        .zip(place.as_ref())
        .is_some_and(|(active, place)| place_matches(active, place))
}

/// A guest needs the guest flag, then any started gallery, region, scene or city of the row.
fn place_matches(active: &WidgetActive, place: &WidgetPlace) -> bool {
    if !place.own_scene && !active.guest_can_activate {
        return false;
    }

    !active.galleries.is_disjoint(&place.started_galleries)
        || !active.regions.is_disjoint(&place.regions)
        || active.scenes.contains(&place.scene)
        || active.cities.contains(&place.city)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GALLERY: u32 = 28019;
    const REGION: (GroupId, ConfigId) = (GroupId(133315035), ConfigId(35001));
    const SCENE: SceneId = SceneId(7);
    const CITY: u32 = 4;

    fn active() -> WidgetActive {
        WidgetActive {
            guest_can_activate: false,
            galleries: BTreeSet::from([GALLERY]),
            regions: BTreeSet::from([REGION]),
            scenes: BTreeSet::from([SCENE]),
            cities: BTreeSet::from([CITY]),
        }
    }

    fn elsewhere() -> WidgetPlace {
        WidgetPlace {
            own_scene: true,
            scene: SceneId(3),
            city: 1,
            started_galleries: BTreeSet::from([1]),
            regions: BTreeSet::from([(GroupId(133315035), ConfigId(35002))]),
        }
    }

    #[test]
    fn any_listed_gallery_region_scene_or_city_makes_the_widget_active() {
        let active = active();
        let started = WidgetPlace {
            started_galleries: BTreeSet::from([1, GALLERY]),
            ..elsewhere()
        };
        let in_region = WidgetPlace {
            regions: BTreeSet::from([REGION]),
            ..elsewhere()
        };
        let in_scene = WidgetPlace {
            scene: SCENE,
            ..elsewhere()
        };
        let in_city = WidgetPlace {
            city: CITY,
            ..elsewhere()
        };

        for place in [started, in_region, in_scene, in_city] {
            assert!(place_matches(&active, &place), "{place:?}");
        }
        assert!(!place_matches(&active, &elsewhere()));
    }

    #[test]
    fn a_guest_matches_only_when_the_row_lets_guests_activate() {
        let guest = WidgetPlace {
            own_scene: false,
            scene: SCENE,
            ..elsewhere()
        };
        let open = WidgetActive {
            guest_can_activate: true,
            ..active()
        };

        assert!(!place_matches(&active(), &guest));
        assert!(place_matches(&open, &guest));
    }

    #[test]
    fn an_empty_row_matches_nowhere() {
        let anywhere = WidgetPlace {
            scene: SCENE,
            city: CITY,
            ..elsewhere()
        };

        assert!(!place_matches(&WidgetActive::default(), &anywhere));
    }
}
