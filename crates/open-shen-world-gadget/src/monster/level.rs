//! The monster and gadget spawn level and the co-op scale of monster props.

use open_shen_ecs::prelude::*;
use open_shen_types::LifeState;
use open_shen_world_combat::{Life, MpScale, adjust_monster_level, refresh_mp_props};
use open_shen_world_group::group::{FromGroup, Group};
use open_shen_world_group::records::GroupRecords;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;

use super::Monster;

/// On a dynamic level dungeon's scene: the world level it was created at, which its groups use.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonWorldLevel(pub u32);

/// On a scene entity: added to every group member's base level there (a dungeon's level revise).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneReviseLevel(pub u32);

/// Script, group and scene revise level, lifted by the world level unless opted out or dungeon.
pub(crate) fn group_spawn_level(world: &World, group: Entity, base_level: u32) -> u32 {
    let base_level = base_level.saturating_add(group_revise_level(world, group));
    let Some(held) = world.get::<Group>(group) else {
        return adjust(world, owner_world_level(world), base_level);
    };
    let scene_revise = world.get::<SceneReviseLevel>(held.key.scene);
    let base_level = base_level.saturating_add(scene_revise.map_or(0, |revise| revise.0));
    // Official `DungeonScene::getGroupInitWorldLevel` is 0 unless the dungeon is dynamic level.
    let dungeon_level = world
        .get::<DungeonWorldLevel>(held.key.scene)
        .map(|level| level.0);
    let in_dungeon = held.scene_kind == SceneKind::Dungeon;
    if held.entry.is_ignore_world_level_revise || (in_dungeon && dungeon_level.is_none()) {
        return base_level;
    }

    let world_level = dungeon_level.unwrap_or_else(|| owner_world_level(world));
    adjust(world, world_level, base_level)
}

/// The group spawn level capped at the top monster curve level, as official caps monsters only.
pub(crate) fn monster_spawn_level(world: &World, group: Entity, base_level: u32) -> u32 {
    let level = group_spawn_level(world, group, base_level);
    let curves = &world.resource::<GameData>().0.monster().curves;
    // Official caps at 0 without curves; a pack lacking them keeps the level instead.
    let top = curves.iter().map(|curve| curve.level).max();
    top.map_or(level, |top| level.min(top))
}

/// Official `AbilityComp::getDungeonReviseLevel`; none outside a dungeon scene.
pub(crate) fn dungeon_revise_level(world: &World, scene: Entity) -> Option<u32> {
    if world.get::<SceneRoot>(scene)?.kind != SceneKind::Dungeon {
        return None;
    }
    let revise = world
        .get::<SceneReviseLevel>(scene)
        .map_or(0, |revise| revise.0);
    let revise = revise.saturating_add(1);
    match world.get::<DungeonWorldLevel>(scene) {
        Some(created) => Some(adjust(world, created.0, revise)),
        None => Some(revise),
    }
}

fn adjust(world: &World, world_level: u32, base_level: u32) -> u32 {
    let data = &world.resource::<GameData>().0;
    adjust_monster_level(data, world_level, base_level)
}

/// Official `getFinalReviseLevel` without the activity growth rows, which nothing loads yet.
fn group_revise_level(world: &World, group: Entity) -> u32 {
    world
        .get::<GroupRecords>(group)
        .map_or(0, |records| records.revise_level)
}

/// 0, so the script level, while the owner has none; official reads `PlayerWorld::getLevel`.
pub(crate) fn owner_world_level(world: &World) -> u32 {
    let owner = world.resource::<WorldOwner>().uid;
    world
        .resource::<PlayerIndex>()
        .get(owner)
        .and_then(|player| world.get::<WorldLevel>(player))
        .map_or(0, |level| level.0)
}

/// The world's player count, held guests included, as monsters spawn and rescale with it.
pub(crate) fn mp_scale(world: &World) -> MpScale {
    let players = world.resource::<PlayerIndex>().len().clamp(1, 4);
    MpScale {
        players: players as u8,
    }
}

/// Official `PlayerWorld::onPlayerCountChange`: only group monsters in big world scenes rescale.
pub fn rescale_monsters(world: &mut World) {
    let mp = mp_scale(world);
    let mut members = world.query_filtered::<(Entity, &FromGroup, &Life), With<Monster>>();
    // A dead monster keeps its group until the death pipeline runs; it stays at 0 HP.
    let monsters: Vec<Entity> = members
        .iter(world)
        .filter(|(_, from, life)| life.state == LifeState::Alive && in_big_world(world, from.group))
        .map(|(monster, ..)| monster)
        .collect();

    for monster in monsters {
        refresh_mp_props(world, monster, mp);
    }
}

fn in_big_world(world: &World, group: Entity) -> bool {
    world
        .get::<Group>(group)
        .is_some_and(|group| group.scene_kind == SceneKind::BigWorld)
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;
    use open_shen_world_combat::{FightProps, HpChange, HpReason, change_hp};
    use open_shen_world_scene::scene::get_or_spawn_scene_of_kind;

    use super::*;
    use crate::testing::{BIG_WORLD, GUEST, Harness, MP_HILI, OWNER, SLIME, TOP_CURVE_LEVEL};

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
    fn a_dynamic_level_dungeon_group_monster_spawns_at_its_created_world_level() {
        let mut harness = at_world_level(8);
        let dungeon = SceneKind::Dungeon;
        let scene = get_or_spawn_scene_of_kind(&mut harness.world, BIG_WORLD, dungeon).unwrap();
        harness.world.entity_mut(scene).insert(DungeonWorldLevel(1));

        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(harness.world.get::<Monster>(monster).unwrap().level, 33);
    }

    #[test]
    fn a_scene_revise_level_is_added_to_a_dungeon_group_monster_level() {
        let mut harness = at_world_level(8);
        let dungeon = SceneKind::Dungeon;
        let scene = get_or_spawn_scene_of_kind(&mut harness.world, BIG_WORLD, dungeon).unwrap();
        harness.world.entity_mut(scene).insert(SceneReviseLevel(24));

        let group = harness.load(scene, 7);

        let monster = harness.monster(group, 1).unwrap();
        assert_eq!(harness.world.get::<Monster>(monster).unwrap().level, 54);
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

    #[test]
    fn a_group_monster_level_caps_at_the_highest_monster_curve_level() {
        let mut harness = Harness::new(&[(7, AT, source(250).as_str())]);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);

        assert_eq!(group_spawn_level(&harness.world, group, 250), 250);
        assert_eq!(
            monster_spawn_level(&harness.world, group, 250),
            TOP_CURVE_LEVEL
        );
        assert_eq!(monster_spawn_level(&harness.world, group, 30), 30);
    }

    fn dungeon(harness: &mut Harness) -> Entity {
        let dungeon = SceneKind::Dungeon;
        get_or_spawn_scene_of_kind(&mut harness.world, BIG_WORLD, dungeon).unwrap()
    }

    #[test]
    fn the_dungeon_revise_level_is_the_scene_revise_plus_one() {
        let mut harness = at_world_level(8);
        let scene = dungeon(&mut harness);
        assert_eq!(dungeon_revise_level(&harness.world, scene), Some(1));

        harness.world.entity_mut(scene).insert(SceneReviseLevel(24));

        assert_eq!(dungeon_revise_level(&harness.world, scene), Some(25));
    }

    #[test]
    fn a_dynamic_dungeon_adjusts_its_revise_level_by_its_world_level() {
        let mut harness = at_world_level(8);
        let scene = dungeon(&mut harness);

        harness
            .world
            .entity_mut(scene)
            .insert((SceneReviseLevel(29), DungeonWorldLevel(1)));

        assert_eq!(dungeon_revise_level(&harness.world, scene), Some(33));
    }

    #[test]
    fn outside_a_dungeon_there_is_no_dungeon_revise_level() {
        let mut harness = at_world_level(8);
        let scene = harness.big_world();
        harness.world.entity_mut(scene).insert(SceneReviseLevel(24));

        assert_eq!(dungeon_revise_level(&harness.world, scene), None);
    }

    fn mp_hili_camp() -> String {
        format!(
            "monsters = {{ {{ config_id = 1, monster_id = {MP_HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        )
    }

    /// A hilichurl at 100 max HP that took `damage`, and its harness.
    fn damaged_mp_hili(kind: SceneKind, damage: f32) -> (Harness, Entity) {
        let mut harness = Harness::new(&[(7, AT, mp_hili_camp().as_str())]);
        let scene = get_or_spawn_scene_of_kind(&mut harness.world, BIG_WORLD, kind).unwrap();
        let group = harness.load(scene, 7);
        let monster = harness.monster(group, 1).unwrap();
        let props = harness.world.get::<FightProps>(monster).unwrap();
        assert_eq!(props.max_hp(), 100.0);

        change_hp(
            &mut harness.world,
            monster,
            HpChange::new(-damage, HpReason::SubAvatar),
        );

        (harness, monster)
    }

    fn hp(harness: &Harness, monster: Entity) -> (f32, f32) {
        let props = harness.world.get::<FightProps>(monster).unwrap();
        (props.max_hp(), props.cur_hp())
    }

    /// The monster's max HP and current HP after it lost half its HP and a guest arrived.
    fn hp_after_a_guest_joins(kind: SceneKind) -> (f32, f32) {
        let (mut harness, monster) = damaged_mp_hili(kind, 50.0);
        harness.add_guest();
        rescale_monsters(&mut harness.world);
        hp(&harness, monster)
    }

    #[test]
    fn a_player_count_change_rescales_monsters_in_the_scene() {
        assert_eq!(hp_after_a_guest_joins(SceneKind::BigWorld), (150.0, 75.0));
    }

    #[test]
    fn a_player_count_change_leaves_dungeon_monsters_alone() {
        assert_eq!(hp_after_a_guest_joins(SceneKind::Dungeon), (100.0, 50.0));
    }

    #[test]
    fn a_player_leaving_rescales_monsters_back() {
        let (mut harness, monster) = damaged_mp_hili(SceneKind::BigWorld, 50.0);
        harness.add_guest();
        rescale_monsters(&mut harness.world);
        assert_eq!(hp(&harness, monster), (150.0, 75.0));

        let guest = harness.player(GUEST);
        harness.world.despawn(guest);
        rescale_monsters(&mut harness.world);

        assert_eq!(hp(&harness, monster), (100.0, 50.0));
    }

    #[test]
    fn a_dying_monster_is_not_rescaled() {
        let (mut harness, monster) = damaged_mp_hili(SceneKind::BigWorld, 100.0);
        let life = harness.world.get::<Life>(monster).unwrap();
        assert_eq!(life.state, LifeState::Dead);

        harness.add_guest();
        rescale_monsters(&mut harness.world);

        assert_eq!(hp(&harness, monster), (100.0, 0.0));
    }
}
