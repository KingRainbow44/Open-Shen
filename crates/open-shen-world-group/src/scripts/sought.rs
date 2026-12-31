//! Compass targets, Local Legends and animals to collect, and how their groups have them.

use std::sync::Arc;

use open_shen_ecs::prelude::*;
use open_shen_lua::{BlockGroupEntry, GroupScript, SuiteScript};
use open_shen_types::{ConfigId, GroupId, SceneId, UnixMillis, Vec3};
use open_shen_world_scene::scene::scene_entity;

use crate::group::{GroupIndex, GroupKey, GroupMembers, MemberKind};
use crate::load::policy_expired;
use crate::proto::GroupStateCompBin;
use crate::records::GroupRecords;
use crate::scripts::MemberLevels;
use crate::scripts::oneoff_gather::{Deaths, saved_gone, saved_state};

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
    /// 0 when the script names none. A group that picks at random may load another.
    first_suite: u32,
    /// The suite a refresh leaves its group in, 0 for none.
    end_suite: u32,
    /// 1-based, the suites its group never refreshes in.
    banned_suites: Vec<u32>,
    refresh_id: Option<u32>,
    /// Its group waits for a script or quest to load it.
    pub is_dynamic: bool,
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
            end_suite: end_suite(script),
            banned_suites: banned_suites(script),
            refresh_id: entry.refresh_id,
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

fn end_suite(script: &GroupScript) -> u32 {
    let init = script.init_config;

    // A random group rolls anew even in its end suite.
    if init.rand_suite { 0 } else { init.end_suite }
}

fn banned_suites(script: &GroupScript) -> Vec<u32> {
    (1..)
        .zip(&script.suites)
        .filter(|(_, suite)| suite.ban_refresh)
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
            return if self.is_dynamic {
                Standing::Gone
            } else {
                self.at_first_load()
            };
        };

        let refreshes = self.refreshes_on_load(world, &saved);
        let deaths = if refreshes {
            Deaths::Oneoff
        } else {
            Deaths::Any
        };
        if saved_gone(&saved, deaths, self.kind).contains(&self.config) {
            return Standing::Gone;
        }

        if refreshes {
            return self.once_refreshed(&saved);
        }

        let mut suites = saved.extra_suites;
        suites.push(saved.suite);

        self.spawned_by(&suites)
    }

    /// The next load picks the suite anew and forgets all but the one-off deaths.
    fn refreshes_on_load(&self, world: &World, saved: &GroupStateCompBin) -> bool {
        let last = UnixMillis(saved.last_refresh_ms);
        let banned = saved.target_suite == 0 && self.banned_suites.contains(&saved.suite);

        !banned && policy_expired(world, self.refresh_id, last)
    }

    /// Keep in sync with `refresh_suite_index`.
    fn once_refreshed(&self, saved: &GroupStateCompBin) -> Standing {
        if saved.target_suite != 0 {
            return self.spawned_by(&[saved.target_suite]);
        }

        if saved.suite != 0 && saved.suite == self.end_suite {
            return self.spawned_by(&[saved.suite]);
        }

        self.at_first_load()
    }

    fn at_first_load(&self) -> Standing {
        match self.first_suite {
            0 => Standing::Up(None),
            suite => self.spawned_by(&[suite]),
        }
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
    use std::time::Duration;

    use super::*;
    use crate::load::{UnloadReason, unload_group};
    use crate::scripts::SceneScripts;
    use crate::suite::{ChestRecords, SuiteState, set_suite};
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

    /// Chests 1 and 2 stand from the start, 2 a one-off.
    const REFRESHED: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 70211012, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, gadget_id = 70211012, pos = { x = 160, y = 0, z = 150 }, isOneoff = true },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1, 2 }, rand_weight = 100 } }
"#;

    const BANNED: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 70211012, pos = { x = 150, y = 0, z = 150 } },
}
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, rand_weight = 100, ban_refresh = true } }
"#;

    /// Target 1 comes with the first suite, 2 with the end suite.
    const ENDED: &str = r#"
gadgets = {
    { config_id = 1, gadget_id = 70211012, pos = { x = 150, y = 0, z = 150 } },
    { config_id = 2, gadget_id = 70211012, pos = { x = 160, y = 0, z = 150 } },
}
init_config = { suite = 1, end_suite = 2 }
suites = {
    { gadgets = { 1 }, rand_weight = 100 },
    { gadgets = { 2 }, rand_weight = 100 },
}
"#;

    /// Saves a group on the 300 s policy with all that `prepare` leaves dead, then waits it out.
    fn standings_past_the_refresh(
        source: &str,
        prepare: impl Fn(&mut World, Entity),
    ) -> Vec<Standing> {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), source)],
            entry_keys: &[(7, "refresh_id = 1")],
            ..Setup::default()
        };
        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        prepare(&mut harness.world, group);
        harness.settle();
        let configs: Vec<u32> = harness.world.resource::<SceneScripts>().0[&BIG_WORLD]
            .sought
            .iter()
            .map(|target| target.config.0)
            .collect();
        for config in configs {
            if let Some(gadget) = harness.member(group, MemberKind::Gadget, config) {
                harness.kill(gadget);
            }
        }

        unload_group(&mut harness.world, group, UnloadReason::OutOfRange);
        harness.settle();
        let saved = standings(&harness);
        assert!(!saved.contains(&Standing::Up(None)), "{saved:?}");
        harness.advance(Duration::from_secs(301));

        standings(&harness)
    }

    #[test]
    fn a_saved_group_past_its_refresh_has_all_but_its_one_offs_back() {
        let standings = standings_past_the_refresh(REFRESHED, |_, _| {});

        assert_eq!(standings, [Standing::Up(None), Standing::Gone]);
    }

    #[test]
    fn a_suite_that_bans_the_refresh_keeps_its_dead() {
        let standings = standings_past_the_refresh(BANNED, |_, _| {});

        assert_eq!(standings, [Standing::Gone]);
    }

    fn to_the_end_suite(world: &mut World, group: Entity) {
        set_suite(world, group, 2, ChestRecords::Clear).unwrap();
    }

    #[test]
    fn a_group_in_its_end_suite_has_that_suites_dead_back() {
        let standings = standings_past_the_refresh(ENDED, to_the_end_suite);

        assert_eq!(standings, [Standing::Hidden, Standing::Up(None)]);
    }

    #[test]
    fn a_refresh_takes_the_target_suite_over_the_end_suite() {
        let standings = standings_past_the_refresh(ENDED, |world, group| {
            to_the_end_suite(world, group);
            world.get_mut::<SuiteState>(group).unwrap().target = 1;
        });

        assert_eq!(standings, [Standing::Up(None), Standing::Hidden]);
    }
}
