//! Home scene groups: only the set the arrangement names, posed by its pieces.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::GroupScript;
use open_shen_types::{ConfigId, GroupId, Vec3};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use tracing::debug;

use crate::group::{GroupIndex, GroupOrigin};
use crate::load::{GroupReload, UnloadReason, load_group, reload_scene, unload_group};

/// Official `GroupOverrideParam` from a home arrangement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupOverride {
    /// The group piece's position; nonzero moves every unlisted member by `center - entry.pos`.
    pub center: Vec3,
    /// Member config id to its position and rotation.
    pub members: BTreeMap<ConfigId, (Vec3, Vec3)>,
}

/// On a home scene: official `group_override_param_map_`, also the scene's whole group set.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct HomeGroups(pub BTreeMap<GroupId, GroupOverride>);

/// Official `SceneHomeBlockGroupComp`: groups load from `HomeGroups`, never around players.
pub(crate) fn is_home_scene(world: &World, scene: Entity) -> bool {
    world
        .get::<SceneRoot>(scene)
        .is_some_and(|root| matches!(root.kind, SceneKind::HomeWorld | SceneKind::HomeRoom))
}

/// Official `reloadGroups`: every loaded group of the scene goes, then `set` loads.
pub fn reload_home_groups(world: &mut World, scene: Entity, set: BTreeMap<GroupId, GroupOverride>) {
    let Ok(mut entity) = world.get_entity_mut(scene) else {
        return;
    };
    entity.insert(HomeGroups(set));

    let loaded = world.resource::<GroupIndex>().of_scene(scene);
    for (_, group) in loaded {
        unload_group(world, group, UnloadReason::Reloaded);
    }

    reload_scene(world, scene);
}

/// A home scene's reload: the set is what it wants; a copy still unloading reloads when done.
pub(crate) fn reload_home(world: &mut World, scene: Entity) {
    let wanted: BTreeSet<GroupId> = world
        .get::<HomeGroups>(scene)
        .map(|groups| groups.0.keys().copied().collect())
        .unwrap_or_default();
    let loaded: BTreeSet<GroupId> = world
        .resource::<GroupIndex>()
        .of_scene(scene)
        .into_iter()
        .map(|(id, _)| id)
        .collect();

    let mut reloads = world.resource_mut::<GroupReload>();
    let record = reloads.0.entry(scene).or_default();
    record.requested = false;
    record.wanted.clone_from(&wanted);

    for id in wanted.difference(&loaded) {
        if let Err(error) = load_group(world, scene, *id, GroupOrigin::Block) {
            debug!("home group {id} not loaded: {error}");
        }
    }
}

/// Official `overrideGroupParam` applied to the script the group loads from.
pub(crate) fn overridden(
    script: &GroupScript,
    entry_pos: Vec3,
    over: &GroupOverride,
) -> GroupScript {
    let pose = |config, pos, rot| over.pose(entry_pos, config, pos, rot);
    let mut script = script.clone();
    for monster in &mut script.monsters {
        (monster.pos, monster.rot) = pose(monster.config_id, monster.pos, monster.rot);
    }
    for npc in &mut script.npcs {
        (npc.pos, npc.rot) = pose(npc.config_id, npc.pos, npc.rot);
    }
    for gadget in &mut script.gadgets {
        (gadget.pos, gadget.rot) = pose(gadget.config_id, gadget.pos, gadget.rot);
    }
    for region in &mut script.regions {
        region.pos = pose(region.config_id, region.pos, Vec3::ZERO).0;
    }
    follow_leaders(&mut script, over);

    script
}

/// Official: a follower takes its leader's override position, none when the leader has none.
fn follow_leaders(script: &mut GroupScript, over: &GroupOverride) {
    let follows: Vec<(ConfigId, ConfigId)> = script.pos_follow.clone().into_iter().collect();
    for (follower, leader) in follows {
        let leader_pos = match over.members.get(&leader) {
            Some((pos, _)) => Some(*pos),
            None if over.center != Vec3::ZERO => member_pos(script, leader),
            None => None,
        };
        if let Some(pos) = leader_pos {
            set_member_pos(script, follower, pos);
        }
    }
}

fn member_pos(script: &GroupScript, config: ConfigId) -> Option<Vec3> {
    let monsters = script.monsters.iter().map(|m| (m.config_id, m.pos));
    let npcs = script.npcs.iter().map(|n| (n.config_id, n.pos));
    let gadgets = script.gadgets.iter().map(|g| (g.config_id, g.pos));
    let regions = script.regions.iter().map(|r| (r.config_id, r.pos));
    let mut members = monsters.chain(npcs).chain(gadgets).chain(regions);

    members.find(|(id, _)| *id == config).map(|(_, pos)| pos)
}

fn set_member_pos(script: &mut GroupScript, config: ConfigId, pos: Vec3) {
    let monsters = script
        .monsters
        .iter_mut()
        .map(|m| (m.config_id, &mut m.pos));
    let npcs = script.npcs.iter_mut().map(|n| (n.config_id, &mut n.pos));
    let gadgets = script.gadgets.iter_mut().map(|g| (g.config_id, &mut g.pos));
    let regions = script.regions.iter_mut().map(|r| (r.config_id, &mut r.pos));
    let members = monsters.chain(npcs).chain(gadgets).chain(regions);

    for (_, member_pos) in members.filter(|(id, _)| *id == config) {
        *member_pos = pos;
    }
}

impl GroupOverride {
    /// A listed member's own pose, else its script pose moved by a nonzero centre.
    fn pose(&self, entry_pos: Vec3, config: ConfigId, pos: Vec3, rot: Vec3) -> (Vec3, Vec3) {
        if let Some(listed) = self.members.get(&config) {
            return *listed;
        }
        if self.center == Vec3::ZERO {
            (pos, rot)
        } else {
            (pos - entry_pos + self.center, rot)
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_scene::entity::Transform;

    use super::*;
    use crate::group::{GroupIndex, MemberKind};
    use crate::load::block_group_script;
    use crate::testing::{Harness, OWNER, Setup};

    const ENTRY: Vec3 = Vec3::new(100.0, 10.0, 100.0);
    const NEAR: Vec3 = Vec3::new(110.0, 10.0, 110.0);

    const GALLERY: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 101, y = 10, z = 102 },
    rot = { x = 0, y = 30, z = 0 } } }
npcs = { { config_id = 2, npc_id = 1, pos = { x = 103, y = 11, z = 100 } } }
gadgets = {
    { config_id = 3, gadget_id = 1, pos = { x = 110, y = 10, z = 120 },
      rot = { x = 0, y = 45, z = 0 }, level = 1 },
    { config_id = 4, gadget_id = 2, pos = { x = 90, y = 12, z = 100 },
      rot = { x = 0, y = 90, z = 0 }, level = 1 }
}
regions = { { config_id = 5, shape = RegionShape.SPHERE, radius = 5,
    pos = { x = 100, y = 10, z = 95 } } }
init_config = { suite = 1 }
suites = { { gadgets = { 3, 4 }, rand_weight = 100 } }
"#;

    fn home() -> (Harness, Entity) {
        let setup = Setup {
            groups: &[(7, ENTRY, GALLERY)],
            world: WorldKind::Home,
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let home = harness.home();
        (harness, home)
    }

    fn script() -> GroupScript {
        let (mut harness, _) = home();
        let script = block_group_script(&mut harness.world, GroupId(7)).unwrap();
        (*script).clone()
    }

    fn board_at(pos: Vec3, rot: Vec3) -> GroupOverride {
        GroupOverride {
            center: Vec3::new(500.0, 20.0, 500.0),
            members: BTreeMap::from([(ConfigId(3), (pos, rot))]),
        }
    }

    fn loaded(harness: &Harness, scene: Entity) -> Vec<u32> {
        let index = harness.world.resource::<GroupIndex>();
        index.of_scene(scene).iter().map(|(id, _)| id.0).collect()
    }

    fn gadget_pos(harness: &Harness, scene: Entity, config: u32) -> Vec3 {
        let group = harness.group(scene, 7).unwrap();
        let member = harness.member(group, MemberKind::Gadget, config).unwrap();
        harness.world.get::<Transform>(member).unwrap().pos
    }

    #[test]
    fn a_listed_member_takes_its_override_pose() {
        let (pos, rot) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 180.0, 0.0));
        let script = overridden(&script(), ENTRY, &board_at(pos, rot));
        let board = &script.gadgets[0];
        assert_eq!((board.pos, board.rot), (pos, rot));
    }

    #[test]
    fn a_nonzero_centre_moves_unlisted_members_by_their_offset_from_the_entry() {
        let over = board_at(Vec3::ZERO, Vec3::ZERO);

        let script = overridden(&script(), ENTRY, &over);

        let monster = &script.monsters[0];
        assert_eq!(monster.pos, Vec3::new(501.0, 20.0, 502.0));
        assert_eq!(monster.rot, Vec3::new(0.0, 30.0, 0.0));
        assert_eq!(script.npcs[0].pos, Vec3::new(503.0, 21.0, 500.0));
        let balloon = &script.gadgets[1];
        assert_eq!(balloon.pos, Vec3::new(490.0, 22.0, 500.0));
        assert_eq!(balloon.rot, Vec3::new(0.0, 90.0, 0.0));
        assert_eq!(script.regions[0].pos, Vec3::new(500.0, 20.0, 495.0));
    }

    #[test]
    fn a_zero_centre_leaves_unlisted_members_as_the_script_has_them() {
        let original = script();
        let over = GroupOverride {
            center: Vec3::ZERO,
            ..board_at(Vec3::ZERO, Vec3::ZERO)
        };

        let script = overridden(&original, ENTRY, &over);

        assert_eq!(script.monsters, original.monsters);
        assert_eq!(script.gadgets[1], original.gadgets[1]);
        assert_eq!(script.regions, original.regions);
    }

    #[test]
    fn a_follower_takes_its_leaders_override_position_and_keeps_its_rotation() {
        let mut followed = script();
        followed.pos_follow =
            BTreeMap::from([(ConfigId(4), ConfigId(3)), (ConfigId(5), ConfigId(1))]);
        let (pos, rot) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 180.0, 0.0));

        let script = overridden(&followed, ENTRY, &board_at(pos, rot));

        let balloon = &script.gadgets[1];
        assert_eq!((balloon.pos, balloon.rot), (pos, Vec3::new(0.0, 90.0, 0.0)));
        assert_eq!(script.regions[0].pos, Vec3::new(501.0, 20.0, 502.0));
    }

    #[test]
    fn a_follower_of_a_member_the_override_leaves_alone_keeps_its_own_pose() {
        let mut followed = script();
        followed.pos_follow = BTreeMap::from([(ConfigId(4), ConfigId(1))]);
        let over = GroupOverride {
            center: Vec3::ZERO,
            ..board_at(Vec3::ZERO, Vec3::ZERO)
        };

        let script = overridden(&followed, ENTRY, &over);

        assert_eq!(script.gadgets[1], followed.gadgets[1]);
    }

    #[test]
    fn a_follower_of_a_listed_leader_outside_the_script_takes_the_listed_position() {
        let mut followed = script();
        followed.pos_follow = BTreeMap::from([(ConfigId(4), ConfigId(9))]);
        let pos = Vec3::new(1.0, 2.0, 3.0);
        let over = GroupOverride {
            center: Vec3::ZERO,
            members: BTreeMap::from([(ConfigId(9), (pos, Vec3::ZERO))]),
        };

        let script = overridden(&followed, ENTRY, &over);

        let balloon = &script.gadgets[1];
        assert_eq!((balloon.pos, balloon.rot), (pos, Vec3::new(0.0, 90.0, 0.0)));
    }

    #[test]
    fn a_home_scene_loads_no_block_group_around_its_players() {
        let (mut harness, home) = home();
        harness.enter(OWNER, home, NEAR);
        harness.tick();
        assert!(loaded(&harness, home).is_empty());
    }

    #[test]
    fn reloading_home_groups_loads_the_set_with_its_poses() {
        let (mut harness, home) = home();
        harness.enter(OWNER, home, NEAR);
        let board = Vec3::new(600.0, 30.0, 610.0);
        let set = BTreeMap::from([(GroupId(7), board_at(board, Vec3::ZERO))]);

        reload_home_groups(&mut harness.world, home, set);
        harness.tick();

        assert_eq!(loaded(&harness, home), [7]);
        assert_eq!(gadget_pos(&harness, home, 3), board);
        assert_eq!(gadget_pos(&harness, home, 4), Vec3::new(490.0, 22.0, 500.0));
    }

    #[test]
    fn a_reload_moves_a_kept_group_and_drops_one_left_out() {
        let (mut harness, home) = home();
        harness.enter(OWNER, home, NEAR);
        let first = BTreeMap::from([(GroupId(7), board_at(Vec3::ZERO, Vec3::ZERO))]);
        reload_home_groups(&mut harness.world, home, first);
        harness.tick();

        let moved = Vec3::new(700.0, 30.0, 700.0);
        let second = BTreeMap::from([(GroupId(7), board_at(moved, Vec3::ZERO))]);
        reload_home_groups(&mut harness.world, home, second);
        harness.tick();
        assert_eq!(gadget_pos(&harness, home, 3), moved);

        reload_home_groups(&mut harness.world, home, BTreeMap::new());
        harness.tick();
        assert!(loaded(&harness, home).is_empty());
    }
}
