use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;

/// Official `PlayerViewMgr`'s default own set.
pub(crate) const DEFAULT_TYPE: u32 = 1;

/// On a group member: its group's vision type; absent means none (the group crate inserts it).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupVisionType(pub u32);

/// A scene's official `mutex_table`: each source vision type and the region types it hides.
pub type VisionTypeMutex = BTreeMap<u32, BTreeSet<u32>>;

/// On the player: its own set, the sets of the regions it stands in, and their union.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct GroupVisionTypes {
    own: BTreeSet<u32>,
    regions: BTreeMap<Entity, BTreeSet<u32>>,
    /// The region types the scene's mutex table leaves standing.
    active: BTreeSet<u32>,
    /// Official `is_region_group_vision_active_`; a new scene starts with it on.
    region_vision: bool,
    final_set: BTreeSet<u32>,
}

impl Default for GroupVisionTypes {
    fn default() -> Self {
        Self {
            own: BTreeSet::from([DEFAULT_TYPE]),
            regions: BTreeMap::new(),
            active: BTreeSet::new(),
            region_vision: true,
            final_set: BTreeSet::from([DEFAULT_TYPE]),
        }
    }
}

impl GroupVisionTypes {
    pub fn own(&self) -> &BTreeSet<u32> {
        &self.own
    }

    /// The own set united with the active region types; official `getGroupVisionTypeSet`.
    pub fn final_set(&self) -> &BTreeSet<u32> {
        &self.final_set
    }

    pub fn contains(&self, vision_type: u32) -> bool {
        self.final_set.contains(&vision_type)
    }

    pub fn regions(&self) -> impl Iterator<Item = Entity> + '_ {
        self.regions.keys().copied()
    }

    fn recalc(&mut self) {
        self.final_set = self.own.clone();
        if self.region_vision {
            self.final_set.extend(self.active.iter().copied());
        }
    }
}

/// Official `fillActiveRegionGroupVisionTypeSet`: region types minus those a held source hides.
fn active_region_types(
    regions: &BTreeMap<Entity, BTreeSet<u32>>,
    mutex: &VisionTypeMutex,
) -> BTreeSet<u32> {
    let types: BTreeSet<u32> = regions.values().flatten().copied().collect();
    let hidden: BTreeSet<u32> = types
        .iter()
        .filter_map(|source| mutex.get(source))
        .flatten()
        .copied()
        .collect();

    types.difference(&hidden).copied().collect()
}

/// Whether `player`'s final set holds `vision_type`; a player never given a set holds only 1.
pub fn holds_group_vision_type(world: &World, player: Entity, vision_type: u32) -> bool {
    match world.get::<GroupVisionTypes>(player) {
        Some(types) => types.contains(vision_type),
        None => vision_type == DEFAULT_TYPE,
    }
}

/// Writes only a changed set back, so `Changed<GroupVisionTypes>` means the sets moved.
fn update(world: &mut World, player: Entity, change: impl FnOnce(&mut GroupVisionTypes)) {
    let Ok(mut held) = world.get_entity_mut(player) else {
        return;
    };
    let mut types = held.get::<GroupVisionTypes>().cloned().unwrap_or_default();
    change(&mut types);
    types.recalc();

    match held.get_mut::<GroupVisionTypes>() {
        Some(mut current) => {
            current.set_if_neq(types);
        }
        None => {
            held.insert(types);
        }
    }
}

/// Official `setGroupVisionTypeSet`: the own set becomes `types`.
pub fn set_group_vision_types(world: &mut World, player: Entity, types: BTreeSet<u32>) {
    update(world, player, |held| held.own = types);
}

/// Official `addGroupVisionTypeSet`: the own set gains `types`.
pub fn add_group_vision_types(world: &mut World, player: Entity, types: &BTreeSet<u32>) {
    update(world, player, |held| held.own.extend(types.iter().copied()));
}

/// Official `delGroupVisionTypeSet`: the own set loses `types`.
pub fn del_group_vision_types(world: &mut World, player: Entity, types: &BTreeSet<u32>) {
    update(world, player, |held| {
        held.own.retain(|kept| !types.contains(kept))
    });
}

/// Official `resetGroupVisionTypeSet`: the own set back to `{1}`.
pub fn reset_group_vision_types(world: &mut World, player: Entity) {
    update(world, player, |held| {
        held.own = BTreeSet::from([DEFAULT_TYPE])
    });
}

/// While an avatar of the player stands in `region`; `mutex` is the scene's table.
pub fn add_region_group_vision_types(
    world: &mut World,
    player: Entity,
    region: Entity,
    types: BTreeSet<u32>,
    mutex: &VisionTypeMutex,
) {
    update(world, player, |held| {
        held.regions.insert(region, types);
        held.active = active_region_types(&held.regions, mutex);
    });
}

pub fn del_region_group_vision_types(
    world: &mut World,
    player: Entity,
    region: Entity,
    mutex: &VisionTypeMutex,
) {
    update(world, player, |held| {
        held.regions.remove(&region);
        held.active = active_region_types(&held.regions, mutex);
    });
}

/// Official `setRegionGroupVisionActive`: off, region sets still count but join no final set.
pub fn set_region_group_vision(world: &mut World, player: Entity, active: bool) {
    update(world, player, |held| held.region_vision = active);
}

/// Official `resetPlayerViewMgr` on a goto: the default sets; the region switch stays.
pub(crate) fn clear_group_vision_types(world: &mut World, player: Entity) {
    update(world, player, |held| {
        *held = GroupVisionTypes {
            region_vision: held.region_vision,
            ..GroupVisionTypes::default()
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_MUTEX: VisionTypeMutex = VisionTypeMutex::new();

    fn set(types: &[u32]) -> BTreeSet<u32> {
        types.iter().copied().collect()
    }

    fn player() -> (World, Entity) {
        let mut world = World::new();
        let player = world.spawn_empty().id();
        (world, player)
    }

    fn own(world: &World, player: Entity) -> Vec<u32> {
        world
            .get::<GroupVisionTypes>(player)
            .map(|types| types.own().iter().copied().collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_player_never_given_a_set_holds_only_type_1() {
        let (world, player) = player();
        assert!(holds_group_vision_type(&world, player, 1));
        assert!(!holds_group_vision_type(&world, player, 9));
    }

    #[test]
    fn set_add_and_del_change_the_own_set_and_reset_restores_type_1() {
        let (mut world, player) = player();

        set_group_vision_types(&mut world, player, set(&[4, 9]));
        assert_eq!(own(&world, player), [4, 9]);
        assert!(!holds_group_vision_type(&world, player, 1));

        add_group_vision_types(&mut world, player, &set(&[2, 9]));
        assert_eq!(own(&world, player), [2, 4, 9]);
        del_group_vision_types(&mut world, player, &set(&[4, 7]));
        assert_eq!(own(&world, player), [2, 9]);
        assert!(holds_group_vision_type(&world, player, 2));

        reset_group_vision_types(&mut world, player);
        assert_eq!(own(&world, player), [1]);
        assert!(!holds_group_vision_type(&world, player, 9));
    }

    #[test]
    fn the_final_set_unites_the_own_set_with_each_region_set() {
        let (mut world, player) = player();
        let [near, far] = [world.spawn_empty().id(), world.spawn_empty().id()];

        add_region_group_vision_types(&mut world, player, near, set(&[5]), &NO_MUTEX);
        add_region_group_vision_types(&mut world, player, far, set(&[5, 6]), &NO_MUTEX);
        assert_eq!(own(&world, player), [1]);
        assert!(holds_group_vision_type(&world, player, 6));

        del_region_group_vision_types(&mut world, player, far, &NO_MUTEX);
        assert!(holds_group_vision_type(&world, player, 5));
        assert!(!holds_group_vision_type(&world, player, 6));
        del_region_group_vision_types(&mut world, player, near, &NO_MUTEX);
        assert!(!holds_group_vision_type(&world, player, 5));
        assert!(holds_group_vision_type(&world, player, 1));
    }

    #[test]
    fn a_held_mutex_source_hides_its_targets_from_region_sets_only() {
        let (mut world, player) = player();
        let [source, target] = [world.spawn_empty().id(), world.spawn_empty().id()];
        let mutex = VisionTypeMutex::from([(321003, set(&[321004])), (8, set(&[7]))]);

        add_region_group_vision_types(&mut world, player, target, set(&[321004, 7]), &mutex);
        assert!(holds_group_vision_type(&world, player, 321004));
        add_region_group_vision_types(&mut world, player, source, set(&[321003]), &mutex);
        assert!(holds_group_vision_type(&world, player, 321003));
        assert!(!holds_group_vision_type(&world, player, 321004));
        assert!(holds_group_vision_type(&world, player, 7));

        add_group_vision_types(&mut world, player, &set(&[321004]));
        assert!(holds_group_vision_type(&world, player, 321004));
        del_group_vision_types(&mut world, player, &set(&[321004]));
        assert!(!holds_group_vision_type(&world, player, 321004));

        del_region_group_vision_types(&mut world, player, source, &mutex);
        assert!(holds_group_vision_type(&world, player, 321004));
    }

    #[test]
    fn forbidding_region_vision_keeps_region_sets_out_until_reverted() {
        let (mut world, player) = player();
        let [early, late] = [world.spawn_empty().id(), world.spawn_empty().id()];
        add_region_group_vision_types(&mut world, player, early, set(&[5]), &NO_MUTEX);

        set_region_group_vision(&mut world, player, false);
        assert!(!holds_group_vision_type(&world, player, 5));
        add_region_group_vision_types(&mut world, player, late, set(&[6]), &NO_MUTEX);
        add_group_vision_types(&mut world, player, &set(&[7]));
        assert!(!holds_group_vision_type(&world, player, 6));
        assert!(holds_group_vision_type(&world, player, 7));

        set_region_group_vision(&mut world, player, true);
        assert!(holds_group_vision_type(&world, player, 5));
        assert!(holds_group_vision_type(&world, player, 6));
    }

    #[test]
    fn a_goto_clear_keeps_region_vision_forbidden() {
        let (mut world, player) = player();
        let region = world.spawn_empty().id();
        set_region_group_vision(&mut world, player, false);

        clear_group_vision_types(&mut world, player);
        add_region_group_vision_types(&mut world, player, region, set(&[5]), &NO_MUTEX);
        assert!(!holds_group_vision_type(&world, player, 5));
    }

    #[test]
    fn clearing_drops_the_region_sets_and_restores_the_default() {
        let (mut world, player) = player();
        let region = world.spawn_empty().id();
        set_group_vision_types(&mut world, player, set(&[4]));
        add_region_group_vision_types(&mut world, player, region, set(&[5]), &NO_MUTEX);

        clear_group_vision_types(&mut world, player);
        assert_eq!(own(&world, player), [1]);
        assert!(!holds_group_vision_type(&world, player, 5));
        del_region_group_vision_types(&mut world, player, region, &NO_MUTEX);
        assert!(holds_group_vision_type(&world, player, 1));
    }
}
