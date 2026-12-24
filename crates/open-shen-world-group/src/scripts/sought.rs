//! The gadgets a treasure compass marks and the Local Legends, and how their groups have them.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::{BlockGroupEntry, GroupScript, SuiteScript};
use open_shen_types::{ConfigId, GroupId, SceneId, Vec3};
use open_shen_world_scene::scene::scene_entity;

use crate::group::{GroupIndex, GroupKey, GroupMembers, MemberKind};
use crate::records::GroupRecords;
use crate::scripts::MemberLevels;
use crate::scripts::oneoff_gather::{saved_gone, saved_state};

#[derive(Clone, Debug, PartialEq)]
pub struct SoughtMember {
    pub kind: MemberKind,
    /// The gadget or monster id.
    pub id: u32,
    pub group: GroupId,
    pub config: ConfigId,
    pub pos: Vec3,
    /// 1-based, the suites that spawn it.
    suites: Vec<u32>,
    /// 0 when the group picks one at random.
    first_suite: u32,
    /// Its group waits for a script or quest to load it.
    is_dynamic: bool,
}

/// A target as its group has it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// With its entity while the group is loaded.
    Up(Option<Entity>),
    /// Not spawned yet.
    Hidden,
    Gone,
}

pub(crate) fn build(
    levels: &MemberLevels,
    groups: &[(BlockGroupEntry, Arc<GroupScript>)],
) -> Vec<SoughtMember> {
    let mut sought = Vec::new();
    for (entry, script) in groups {
        let gadgets = script.gadgets.iter().map(|gadget| {
            let id = gadget.gadget_id.0;
            (MemberKind::Gadget, id, gadget.config_id, gadget.pos)
        });
        let monsters = script.monsters.iter().map(|monster| {
            let id = monster.monster_id.0;
            (MemberKind::Monster, id, monster.config_id, monster.pos)
        });

        let wanted = gadgets
            .chain(monsters)
            .filter(|(kind, id, ..)| levels.sought.contains(&(*kind, *id)));
        sought.extend(wanted.map(|(kind, id, config, pos)| SoughtMember {
            kind,
            id,
            group: entry.id,
            config,
            pos,
            suites: suites_spawning(script, kind, config),
            first_suite: script.init_config.suite,
            is_dynamic: entry.dynamic_load,
        }));
    }

    sought
}

fn suites_spawning(script: &GroupScript, kind: MemberKind, config: ConfigId) -> Vec<u32> {
    let spawns = |suite: &SuiteScript| match kind {
        MemberKind::Monster => suite.monsters.contains(&config),
        _ => suite.gadgets.contains(&config),
    };

    (1..)
        .zip(&script.suites)
        .filter(|(_, suite)| spawns(suite))
        .map(|(number, _)| number)
        .collect()
}

impl SoughtMember {
    pub fn standing(&self, world: &World, scene: SceneId) -> Standing {
        let loaded = scene_entity(world, scene).and_then(|scene| {
            let key = GroupKey { scene, group: self.group };
            world.resource::<GroupIndex>().get(key)
        });

        match loaded {
            Some(group) => self.in_loaded(world, group),
            None => self.in_saved(world, scene),
        }
    }

    fn in_loaded(&self, world: &World, group: Entity) -> Standing {
        let members = world.get::<GroupMembers>(group);
        let member = members.and_then(|members| members.get(self.kind, self.config));
        if member.is_some() {
            return Standing::Up(member);
        }

        let gone = world.get::<GroupRecords>(group).is_some_and(|records| {
            let opened =
                self.kind == MemberKind::Gadget && records.opened_chests.contains(&self.config);
            opened || records.is_dead(self.kind, self.config)
        });
        if gone {
            Standing::Gone
        } else {
            Standing::Hidden
        }
    }

    fn in_saved(&self, world: &World, scene: SceneId) -> Standing {
        let Some(saved) = saved_state(world, scene, self.group) else {
            return match (self.is_dynamic, self.first_suite) {
                (true, _) => Standing::Gone,
                (false, 0) => Standing::Up(None),
                (false, suite) => self.spawned_by(&[suite]),
            };
        };

        if saved_gone(&saved, self.kind).contains(&self.config) {
            return Standing::Gone;
        }

        let mut suites = saved.extra_suites;
        suites.push(saved.suite);

        self.spawned_by(&suites)
    }

    fn spawned_by(&self, suites: &[u32]) -> Standing {
        if self.suites.iter().any(|suite| suites.contains(suite)) {
            Standing::Up(None)
        } else {
            Standing::Hidden
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::{UnloadReason, unload_group};
    use crate::scripts::SceneScripts;
    use crate::testing::{BIG_WORLD, Harness, SOUGHT_GADGET, Setup};

    /// Chest 1 stands from the start, chest 2 comes with suite 2.
    const CHESTS: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 70211012, pos = { x = 150, y = 0, z = 150 }, isOneoff = true },
    { config_id = 2, gadget_id = 70211012, pos = { x = 160, y = 0, z = 150 }, isOneoff = true },
    { config_id = 3, gadget_id = 7, pos = { x = 170, y = 0, z = 150 } },
}
init_config = { suite = 1 }
suites = {
    { gadgets = { 1, 3 }, rand_weight = 100 },
    { gadgets = { 2 }, rand_weight = 100 },
}
"#;

    fn harness() -> Harness {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), CHESTS)],
            ..Setup::default()
        };

        Harness::new(setup)
    }

    fn standings(harness: &Harness) -> Vec<Standing> {
        let scripts = harness.world.resource::<SceneScripts>().clone();
        let sought = &scripts.0[&BIG_WORLD].sought;
        assert!(sought.iter().all(|target| target.id == SOUGHT_GADGET.0));

        sought
            .iter()
            .map(|target| target.standing(&harness.world, BIG_WORLD))
            .collect()
    }

    #[test]
    fn a_group_never_visited_offers_what_its_first_suite_spawns() {
        let harness = harness();

        assert_eq!(standings(&harness), [Standing::Up(None), Standing::Hidden]);
    }

    #[test]
    fn a_loaded_target_names_its_entity_and_a_dead_one_stays_gone_once_saved() {
        let mut harness = harness();
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        let chest = harness.member(group, MemberKind::Gadget, 1).unwrap();
        let loaded = standings(&harness);

        harness.kill(chest);
        let dead = standings(&harness);
        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();

        assert_eq!(loaded, [Standing::Up(Some(chest)), Standing::Hidden]);
        assert_eq!(dead, [Standing::Gone, Standing::Hidden]);
        assert_eq!(standings(&harness), dead);
    }
}
