//! Official `DigActivity`'s searching targets, the one part its scripts write.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::NewActivityType;
use open_shen_types::{GroupId, Vec3};

use crate::dungeon_context::opening_of_type;
use crate::ids::ActivityId;

/// Official `searching_target_map_` by group link bundle: never saved, as official keeps it.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DigTargets(pub BTreeMap<u32, DigTarget>);

/// Official `DigActivity::SearchingTarget`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigTarget {
    pub group: GroupId,
    pub config_id: u32,
    /// The target gadget's script position.
    pub pos: Vec3,
    /// The bundle's hint group position.
    pub center: Vec3,
}

/// Official `findOpenningActivity<DigActivity>`.
pub fn opening_dig(world: &World, player: Entity) -> Option<ActivityId> {
    opening_of_type(world, player, NewActivityType::Dig).map(|(activity, _)| activity)
}

/// Official `setSearchingTarget`'s write; false when the bundle already holds that gadget.
pub fn set_target(world: &mut World, player: Entity, bundle_id: u32, target: DigTarget) -> bool {
    let targets = world.get::<DigTargets>(player);
    let held = targets.and_then(|targets| targets.0.get(&bundle_id));
    if held.is_some_and(|held| held.group == target.group && held.config_id == target.config_id) {
        return false;
    }

    let Ok(mut entity) = world.get_entity_mut(player) else {
        return false;
    };
    let mut targets = entity.entry::<DigTargets>().or_default();
    targets.get_mut().0.insert(bundle_id, target);

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn target(config_id: u32) -> DigTarget {
        DigTarget {
            group: GroupId(7),
            config_id,
            pos: Vec3::new(1.0, 0.0, 1.0),
            center: Vec3::ZERO,
        }
    }

    #[test]
    fn the_dig_target_changes_once_per_bundle() {
        let mut harness = Harness::new();
        let player = harness.player;

        assert!(set_target(&mut harness.world, player, 1, target(60)));
        assert!(!set_target(&mut harness.world, player, 1, target(60)));
        assert!(set_target(&mut harness.world, player, 1, target(61)));
        assert!(set_target(&mut harness.world, player, 2, target(61)));

        let targets = harness.world.get::<DigTargets>(player).unwrap();
        assert_eq!(targets.0.get(&1).map(|held| held.config_id), Some(61));
        assert_eq!(targets.0.len(), 2);
    }
}
