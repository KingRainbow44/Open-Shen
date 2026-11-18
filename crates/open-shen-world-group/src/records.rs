use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_types::{ConfigId, UnixMillis};

use crate::event::GroupMonstersCleared;
use crate::group::{FromGroup, Group, GroupMembers, MemberKind};
use crate::suite::ChestRecords;
use crate::tide::{MonsterTides, TideState, on_tide_member_died};

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct GroupRecords {
    pub dead: BTreeSet<(MemberKind, ConfigId)>,
    /// Value: the entry's replaceable version when it died.
    pub oneoff_dead: BTreeMap<(MemberKind, ConfigId), u32>,
    pub opened_chests: BTreeSet<ConfigId>,
    pub gather_refresh: BTreeMap<ConfigId, UnixMillis>,
    /// Saved trigger counts by trigger config id, taken when the trigger is added again.
    pub trigger_counts: BTreeMap<ConfigId, u32>,
    pub last_refresh: UnixMillis,
    pub revise_level: u32,
}

impl GroupRecords {
    pub(crate) fn is_dead(&self, kind: MemberKind, config: ConfigId) -> bool {
        self.dead.contains(&(kind, config)) || self.oneoff_dead.contains_key(&(kind, config))
    }

    /// Dead lists clear on a refresh; one-off records stay, chest records unless `Clear`.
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathKind {
    Killed,
    Removed,
}

/// Called by world-gadget once a member died; updates records, tides and the cleared event.
pub fn on_member_died(world: &mut World, member: Entity, kind: DeathKind) {
    let Some(from) = world.get::<FromGroup>(member).copied() else {
        return;
    };
    let group = from.group;
    let Some(group_ref) = world.get::<Group>(group) else {
        return;
    };
    let script = group_ref.script.clone();
    let scene_id = group_ref.scene_id;
    let version = group_ref
        .entry
        .replaceable
        .map_or(0, |replaceable| replaceable.version);
    let key = world
        .get::<GroupMembers>(group)
        .and_then(|members| members.kind_of(member));
    if let Some(key) = key
        && let Some(mut members) = world.get_mut::<GroupMembers>(group)
    {
        members.0.remove(&key);
    }
    let member_kind = key.map(|(kind, _)| kind);
    if kind == DeathKind::Killed {
        let oneoff = match member_kind {
            Some(MemberKind::Monster) => script
                .monsters
                .iter()
                .find(|monster| monster.config_id == from.config_id)
                .map(|monster| monster.is_oneoff),
            Some(MemberKind::Gadget) => script
                .gadgets
                .iter()
                .find(|gadget| gadget.config_id == from.config_id)
                .map(|gadget| gadget.is_oneoff),
            _ => None,
        };
        if let (Some(member_kind), Some(oneoff)) = (member_kind, oneoff)
            && let Some(mut records) = world.get_mut::<GroupRecords>(group)
        {
            records.dead.insert((member_kind, from.config_id));
            if oneoff {
                records
                    .oneoff_dead
                    .insert((member_kind, from.config_id), version);
            }
        }
    }
    on_tide_member_died(world, group, member);
    if kind == DeathKind::Killed
        && member_kind == Some(MemberKind::Monster)
        && group_cleared(world, group)
    {
        let uid = None;
        let cleared = GroupMonstersCleared {
            scene_id,
            group_id: from.group_id,
            uid,
        };
        emit(world, cleared);
    }
}

/// No living monster and no running tide (047 and 050).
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
