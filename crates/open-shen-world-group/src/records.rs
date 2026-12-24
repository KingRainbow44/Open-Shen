use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::{GroupScript, Replaceable};
use open_shen_resources::GatherSaveType;
use open_shen_types::{ConfigId, UnixMillis};
use open_shen_world_scene::scene::is_retired;

use crate::event::GroupMonstersCleared;
use crate::group::{FromGroup, Group, GroupMembers, MemberKind};
use crate::suite::{ChestRecords, SuiteState, suite_script};
use crate::tide::pool::on_pool_member_died;
use crate::tide::{MonsterTides, TideState, on_tide_member_died};

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct GroupRecords {
    pub dead: BTreeSet<(MemberKind, ConfigId)>,
    /// Value: the entry's replaceable version when it died.
    pub oneoff_dead: BTreeMap<(MemberKind, ConfigId), u32>,
    pub opened_chests: BTreeSet<ConfigId>,
    pub gather_refresh: BTreeMap<ConfigId, UnixMillis>,
    /// The time a day-begin save type's points count from.
    pub gather_save_refresh: BTreeMap<GatherSaveType, UnixMillis>,
    /// Saved trigger counts by trigger config id, taken when the trigger is added again.
    pub trigger_counts: BTreeMap<ConfigId, u32>,
    pub last_refresh: UnixMillis,
    pub revise_level: u32,
    /// Whether the group is replaceable, with the version it was set at.
    pub is_replaceable: bool,
    pub replaceable_version: u32,
}

/// A save keeps its flag only past the entry's version, or under `new_bin_only`.
pub(crate) fn replaceable(entry: Option<Replaceable>, saved: Option<(bool, u32)>) -> (bool, u32) {
    // Stores the entry's version + 1, so a flag set after this load outlives the entry.
    match (entry, saved) {
        (Some(entry), Some((_, version))) if !entry.new_bin_only && version <= entry.version => {
            (entry.value, entry.version.saturating_add(1))
        }
        (_, Some(saved)) => saved,
        (Some(entry), None) => (entry.value, entry.version.saturating_add(1)),
        (None, None) => (false, 0),
    }
}

impl GroupRecords {
    pub(crate) fn is_dead(&self, kind: MemberKind, config: ConfigId) -> bool {
        self.dead.contains(&(kind, config)) || self.oneoff_dead.contains_key(&(kind, config))
    }

    /// Dead lists clear on a refresh.
    ///
    /// One-off records stay, chest records unless `Clear`.
    pub(crate) fn clean_for_refresh(&mut self, chest: ChestRecords) {
        self.dead.clear();
        if chest == ChestRecords::Clear {
            self.opened_chests.clear();
        }
    }

    /// One-off records older than the entry's replaceable version are forgotten.
    pub(crate) fn expire_oneoff(&mut self, version: u32) {
        self.oneoff_dead.retain(|_, recorded| *recorded >= version);
    }

    /// Saves from 0.1.7 and before may hold one, which would keep the chest away for good.
    pub(crate) fn forget_boss_chests(&mut self, script: &GroupScript) {
        self.oneoff_dead.retain(|&(kind, config), _| {
            kind != MemberKind::Gadget
                || !script
                    .gadgets
                    .iter()
                    .any(|gadget| gadget.config_id == config && gadget.boss_chest.is_some())
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathKind {
    Killed,
    Removed,
}

/// Takes `FromGroup` by value, so it may run after the member's despawn.
pub fn on_member_died(world: &mut World, member: Entity, from: FromGroup, death: DeathKind) {
    let group = from.group;
    let Some(group_ref) = world.get::<Group>(group) else {
        return;
    };

    let script = group_ref.script.clone();
    let (scene, scene_id) = (group_ref.key.scene, group_ref.scene_id);
    let version = group_ref
        .entry
        .replaceable
        .map_or(0, |replaceable| replaceable.version);
    let key = (from.kind, from.config_id);
    if let Some(mut members) = world.get_mut::<GroupMembers>(group)
        && members.0.get(&key) == Some(&member)
    {
        members.0.remove(&key);
    }

    if death == DeathKind::Killed {
        record_deleted(world, from);
        if script_oneoff(world, &script, from) == Some(true)
            && let Some(mut records) = world.get_mut::<GroupRecords>(group)
        {
            records.oneoff_dead.insert(key, version);
        }
    }

    on_tide_member_died(world, group, member);
    on_pool_member_died(world, group, member);
    // A retired scene's id finds the fresh instance, which this clear is not about.
    if death == DeathKind::Killed
        && from.kind == MemberKind::Monster
        && group_cleared(world, group)
        && !is_retired(world, scene)
    {
        let uid = None;
        let cleared = GroupMonstersCleared { scene_id, group_id: from.group_id, uid };
        emit(world, cleared);
    }
}

/// A one-off is recorded at the kill, before it settles.
pub fn record_oneoff_death(world: &mut World, from: FromGroup) {
    let Some(group_ref) = world.get::<Group>(from.group) else {
        return;
    };

    if script_oneoff(world, &group_ref.script, from) != Some(true) {
        return;
    }

    let version = group_ref
        .entry
        .replaceable
        .map_or(0, |replaceable| replaceable.version);
    if let Some(mut records) = world.get_mut::<GroupRecords>(from.group) {
        records
            .oneoff_dead
            .insert((from.kind, from.config_id), version);
    }
}

/// Records a deletion, keeping dead only a monster or gadget of the current suite.
pub fn record_deleted(world: &mut World, from: FromGroup) {
    let Some(group) = world.get::<Group>(from.group) else {
        return;
    };

    let suite = world
        .get::<SuiteState>(from.group)
        .map_or(0, |state| state.main);
    if !is_init_config(&group.script, suite, from) {
        return;
    }

    if let Some(mut records) = world.get_mut::<GroupRecords>(from.group) {
        records.dead.insert((from.kind, from.config_id));
    }
}

/// A flow group's disk number indexes `suites` there too.
fn is_init_config(script: &GroupScript, suite: u32, from: FromGroup) -> bool {
    if script.init_config.suite == 0 {
        return false;
    }

    let Some(suite) = suite_script(script, suite) else {
        return false;
    };

    match from.kind {
        MemberKind::Monster => suite.monsters.contains(&from.config_id),
        MemberKind::Gadget => suite.gadgets.contains(&from.config_id),
        MemberKind::Npc | MemberKind::Region => false,
    }
}

/// Saves hold loot taken before its script said `isOneoff`, and a refresh would bring it back.
///
/// Skips other dead gadgets, a script may have removed them.
pub(crate) fn recover_oneoff_loot(world: &mut World, group: Entity) {
    let (Some(held), Some(records)) = (world.get::<Group>(group), world.get::<GroupRecords>(group))
    else {
        return;
    };

    // A bumped version forgets its one-offs, so we can't tell those from an old save's.
    let version = held.entry.replaceable.map_or(0, |entry| entry.version);
    if version != 0 {
        return;
    }

    let taken = records
        .opened_chests
        .iter()
        .chain(records.gather_refresh.keys());
    let oneoffs: Vec<_> = taken
        .map(|config| FromGroup {
            group,
            group_id: held.key.group,
            config_id: *config,
            kind: MemberKind::Gadget,
        })
        .filter(|from| script_oneoff(world, &held.script, *from) == Some(true))
        .map(|from| (from.kind, from.config_id))
        .collect();

    if let Some(mut records) = world.get_mut::<GroupRecords>(group) {
        for key in oneoffs {
            records.oneoff_dead.entry(key).or_insert(version);
        }
    }
}

/// `None` when the script has no such monster or gadget.
///
/// The viewpoint overlay adds gadgets. A boss chest never counts, its boss comes back.
fn script_oneoff(world: &World, script: &GroupScript, from: FromGroup) -> Option<bool> {
    match from.kind {
        MemberKind::Monster => script
            .monsters
            .iter()
            .find(|monster| monster.config_id == from.config_id)
            .map(|monster| monster.is_oneoff),
        MemberKind::Gadget => script
            .gadgets
            .iter()
            .find(|gadget| gadget.config_id == from.config_id)
            .map(|gadget| {
                let oneoff = gadget.is_oneoff || overlay_oneoff(world, from);

                oneoff && gadget.boss_chest.is_none()
            }),
        _ => None,
    }
}

/// Every viewpoint is one-off, against the scripts that leave some without `isOneoff`.
fn overlay_oneoff(world: &World, from: FromGroup) -> bool {
    world
        .resource::<GameData>()
        .0
        .scene()
        .viewpoint_oneoffs
        .contains(from.group_id, from.config_id)
}

/// No living monster and no running tide.
pub fn group_cleared(world: &World, group: Entity) -> bool {
    let monsters = world
        .get::<GroupMembers>(group)
        .is_some_and(|members| members.of_kind(MemberKind::Monster).next().is_some());
    let tides = world.get::<MonsterTides>(group).is_some_and(|tides| {
        tides
            .0
            .values()
            .any(|tide| tide.state != TideState::Finished)
    });

    !monsters && !tides
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::suite::{add_extra_suite, kill_extra_suite};
    use crate::testing::{Harness, Setup};

    const GROUP: &str = r#"
monsters = { { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { rand_weight = 100 }, { monsters = { 1 }, rand_weight = 100 } }
"#;

    #[test]
    fn group_cleared_is_false_while_a_tide_runs() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        assert!(group_cleared(&harness.world, group));
        crate::tide::start_tide(&mut harness.world, group, 1, vec![ConfigId(1)], 2, 1, 1).unwrap();
        harness.settle();
        let monster = harness.member(group, MemberKind::Monster, 1).unwrap();
        assert!(crate::tide::pause_tide(&mut harness.world, group, 1));
        harness.kill(monster);
        assert!(harness.member(group, MemberKind::Monster, 1).is_none());
        assert!(!group_cleared(&harness.world, group));
    }

    #[test]
    fn a_monster_killed_by_kill_extra_suite_is_not_recorded_and_still_clears_the_group() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        assert!(!group_cleared(&harness.world, group));
        kill_extra_suite(&mut harness.world, group, 2).unwrap();
        harness.settle();
        let records = harness.world.get::<GroupRecords>(group).unwrap();
        assert!(records.dead.is_empty());
        assert!(group_cleared(&harness.world, group));
        assert_eq!(harness.events::<GroupMonstersCleared>().len(), 1);
    }

    const ONEOFF: &str = r#"
monsters = {
    { config_id = 1, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1, isOneoff = true },
    { config_id = 2, monster_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 },
}
init_config = { suite = 1 }
suites = { { monsters = { 2 }, rand_weight = 100 }, { monsters = { 1 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_oneoff_killed_outside_the_current_suite_keeps_only_its_oneoff_record() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), ONEOFF)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        let group = harness.load(scene, 7);
        add_extra_suite(&mut harness.world, group, 2).unwrap();
        for config in [1, 2] {
            let monster = harness.member(group, MemberKind::Monster, config).unwrap();
            harness.kill(monster);
        }

        let records = harness.world.get::<GroupRecords>(group).unwrap();
        let dead: Vec<_> = records.dead.iter().map(|(_, config)| config.0).collect();
        assert_eq!(dead, [2]);
        assert!(
            records
                .oneoff_dead
                .contains_key(&(MemberKind::Monster, ConfigId(1)))
        );
    }

    #[test]
    fn a_save_keeps_its_replaceable_flag_only_past_the_entry_version_or_new_bin_only() {
        let entry =
            |value, version, new_bin_only| Some(Replaceable { value, version, new_bin_only });
        assert_eq!(replaceable(entry(true, 2, false), None), (true, 3));
        assert_eq!(replaceable(None, None), (false, 0));
        assert_eq!(replaceable(None, Some((true, 0))), (true, 0));
        assert_eq!(
            replaceable(entry(true, 2, false), Some((false, 2))),
            (true, 3)
        );
        assert_eq!(
            replaceable(entry(true, 2, false), Some((false, 3))),
            (false, 3)
        );
        assert_eq!(
            replaceable(entry(true, 2, true), Some((false, 0))),
            (false, 0)
        );
    }
}
