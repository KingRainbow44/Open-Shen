//! The monster and gadget spawn level, as official `Group::getAdjustedLevel`.

use open_shen_ecs::prelude::*;
use open_shen_world_combat::adjust_monster_level;
use open_shen_world_group::group::Group;
use open_shen_world_group::records::GroupRecords;
use open_shen_world_scene::kind::SceneKind;

/// Script plus group revise level, lifted by the owner's world level unless opted out or dungeon.
pub(crate) fn group_spawn_level(world: &World, group: Entity, base_level: u32) -> u32 {
    let base_level = base_level.saturating_add(group_revise_level(world, group));
    // Official `DungeonScene::getGroupInitWorldLevel` is 0 unless the dungeon is dynamic level.
    let ignored = world.get::<Group>(group).is_some_and(|group| {
        group.entry.is_ignore_world_level_revise || group.scene_kind == SceneKind::Dungeon
    });
    if ignored {
        return base_level;
    }

    let data = &world.resource::<GameData>().0;
    adjust_monster_level(data, owner_world_level(world), base_level)
}

/// Official `getFinalReviseLevel` without the activity growth rows, which nothing loads yet.
fn group_revise_level(world: &World, group: Entity) -> u32 {
    world
        .get::<GroupRecords>(group)
        .map_or(0, |records| records.revise_level)
}

/// 0, so the script level, while the owner has none; official reads `PlayerWorld::getLevel`.
fn owner_world_level(world: &World) -> u32 {
    let owner = world.resource::<WorldOwner>().uid;
    world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<WorldLevel>(player))
        .map_or(0, |level| level.0)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;
    use open_shen_world_scene::scene::get_or_spawn_scene_of_kind;

    use super::*;
    use crate::monster::Monster;
    use crate::testing::{BIG_WORLD, Harness, OWNER, SLIME};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    fn source(level: u32) -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {SLIME}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = {level} }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    fn at_world_level(world_level: u32) -> Harness {
        let mut harness = Harness::new(&[(7, AT, source(30).as_str())]);
        let player = harness.player(OWNER);
        harness
            .world
            .entity_mut(player)
            .insert(WorldLevel(world_level));
        harness
    }

    #[test]
    fn a_group_monster_spawns_at_the_world_level_adjusted_level() {
        let mut harness = at_world_level(1);
        let scene = harness.big_world();

        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(harness.world.get::<Monster>(monster).unwrap().level, 33);
    }

    #[test]
    fn world_level_zero_keeps_the_script_level() {
        let mut harness = at_world_level(0);
        let scene = harness.big_world();

        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(harness.world.get::<Monster>(monster).unwrap().level, 30);
    }

    #[test]
    fn a_dungeon_group_monster_keeps_the_script_level() {
        let mut harness = at_world_level(8);
        let dungeon = SceneKind::Dungeon;
        let scene = get_or_spawn_scene_of_kind(&mut harness.world, BIG_WORLD, dungeon).unwrap();

        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(harness.world.get::<Monster>(monster).unwrap().level, 30);
    }

    #[test]
    fn the_group_revise_level_is_added_before_the_world_level_adjusts_it() {
        let mut harness = at_world_level(1);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.revise_level = 4;

        assert_eq!(group_spawn_level(&harness.world, group, 30), 36);
    }

    #[test]
    fn a_group_ignoring_the_world_level_still_takes_its_revise_level() {
        let mut harness = at_world_level(8);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        let mut held = harness.world.get_mut::<Group>(group).unwrap();
        held.entry.is_ignore_world_level_revise = true;
        let mut records = harness.world.get_mut::<GroupRecords>(group).unwrap();
        records.revise_level = 4;

        assert_eq!(group_spawn_level(&harness.world, group, 1), 5);
    }

    #[test]
    fn a_group_ignoring_the_world_level_keeps_the_script_level() {
        let mut harness = at_world_level(8);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        assert_eq!(group_spawn_level(&harness.world, group, 1), 75);

        let mut held = harness.world.get_mut::<Group>(group).unwrap();
        held.entry.is_ignore_world_level_revise = true;

        assert_eq!(group_spawn_level(&harness.world, group, 1), 1);
    }
}
