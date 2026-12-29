pub mod dynamic;
pub mod home;
pub mod origin;
pub mod variable;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::query::QueryState;
use bevy_ecs::system::Local;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_lua::{BlockGroupEntry, GroupScript};
use open_shen_types::{BlockId, ConfigId, GroupId, SceneId, Uid};
use open_shen_world_scene::entity::ConfigRef;
use open_shen_world_scene::kind::SceneKind;

use crate::challenge::ChallengeIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupKey {
    pub scene: Entity,
    pub group: GroupId,
}

/// A group entity has no `InScene`: its scene is `key.scene`.
#[derive(Component)]
#[component(on_insert = index_group, on_discard = unindex_group)]
pub struct Group {
    pub key: GroupKey,
    pub scene_id: SceneId,
    /// Outlives the scene's `SceneRoot`, so an orphan still knows where it saves.
    pub scene_kind: SceneKind,
    pub block: BlockId,
    pub script: Arc<GroupScript>,
    pub entry: BlockGroupEntry,
    pub life: GroupLife,
    pub handling: Handling,
    pub origin: GroupOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupLife {
    Active,
    Unloading,
}

/// `Muted` drops events raised during a suite clean.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    Running,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupOrigin {
    Block,
    Dynamic,
    /// A world spawns entry standing in for a block whose script the pack lacks.
    Overlay,
    /// The id is the scene's counter, never a block group's.
    Pattern {
        pattern_id: u32,
        parent_quest: u32,
    },
}

impl GroupOrigin {
    pub fn is_pattern(self) -> bool {
        matches!(self, Self::Pattern { .. })
    }
}

#[derive(Resource, Default, Debug)]
pub struct GroupIndex(HashMap<GroupKey, Entity>);

/// Ids 1 to 9999 per scene, a namespace apart from `GroupIndex`.
#[derive(Resource, Default, Debug)]
pub struct PatternGroupIndex {
    groups: HashMap<GroupKey, Entity>,
    pub(crate) last_id: HashMap<Entity, u32>,
}

impl PatternGroupIndex {
    pub fn get(&self, key: GroupKey) -> Option<Entity> {
        self.groups.get(&key).copied()
    }

    pub(crate) fn any_with_id(&self, group: GroupId) -> bool {
        self.groups.keys().any(|key| key.group == group)
    }

    pub(crate) fn of_scene(&self, scene: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.groups
            .iter()
            .filter(move |(key, _)| key.scene == scene)
            .map(|(_, group)| *group)
    }
}

impl GroupIndex {
    pub fn get(&self, key: GroupKey) -> Option<Entity> {
        self.0.get(&key).copied()
    }

    /// Every scene's copy of a group runs one Lua chunk, keyed by group id alone.
    pub(crate) fn any_with_id(&self, group: GroupId) -> bool {
        self.0.keys().any(|key| key.group == group)
    }

    /// Loaded groups of `scene`, ascending by group id.
    pub fn of_scene(&self, scene: Entity) -> Vec<(GroupId, Entity)> {
        let mut groups: Vec<_> = self
            .0
            .iter()
            .filter(|(key, _)| key.scene == scene)
            .map(|(key, entity)| (key.group, *entity))
            .collect();
        groups.sort_unstable();

        groups
    }
}

fn index_group(mut world: DeferredWorld, context: HookContext) {
    let held = world
        .get::<Group>(context.entity)
        .expect("on_insert runs with the component present");
    let (key, pattern) = (held.key, held.origin.is_pattern());
    if pattern {
        let mut index = world.resource_mut::<PatternGroupIndex>();
        index.groups.insert(key, context.entity);
    } else {
        let mut index = world.resource_mut::<GroupIndex>();
        index.0.insert(key, context.entity);
    }
}

fn unindex_group(mut world: DeferredWorld, context: HookContext) {
    let held = world
        .get::<Group>(context.entity)
        .expect("on_discard runs before the component is gone");
    let (key, pattern) = (held.key, held.origin.is_pattern());
    let groups = if pattern {
        &mut world
            .resource_mut::<PatternGroupIndex>()
            .into_inner()
            .groups
    } else {
        &mut world.resource_mut::<GroupIndex>().into_inner().0
    };

    if groups.get(&key) == Some(&context.entity) {
        groups.remove(&key);
    }
}

/// Players viewing at least one member, with counts.
///
/// 0 while a [`LastSightGone`] is queued: they still hear how a challenge ends.
#[derive(Component, Debug, Default)]
pub struct GroupViewers(pub(crate) BTreeMap<Uid, u32>);

impl GroupViewers {
    pub fn uids(&self) -> impl Iterator<Item = Uid> + '_ {
        self.0.keys().copied()
    }
}

/// On every monster, gadget, NPC and region a group spawned.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct FromGroup {
    pub group: Entity,
    pub group_id: GroupId,
    pub config_id: ConfigId,
    pub kind: MemberKind,
}

/// The group member behind a Lua call's entity.
pub(crate) fn lua_member(world: &World, entity: Entity) -> Option<ConfigRef> {
    let from = world.get::<FromGroup>(entity)?;
    Some(ConfigRef { group: from.group_id, config: from.config_id })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MemberKind {
    Monster,
    Gadget,
    Npc,
    Region,
}

#[derive(Component, Debug, Default)]
pub struct GroupMembers(pub(crate) BTreeMap<(MemberKind, ConfigId), Entity>);

impl GroupMembers {
    pub fn get(&self, kind: MemberKind, config: ConfigId) -> Option<Entity> {
        self.0.get(&(kind, config)).copied()
    }

    pub fn of_kind(&self, kind: MemberKind) -> impl Iterator<Item = (ConfigId, Entity)> + '_ {
        self.0
            .iter()
            .filter(move |((member_kind, _), _)| *member_kind == kind)
            .map(|((_, config), entity)| (*config, *entity))
    }
}

/// Unloads and suite swaps unlist through `remove_member` first.
pub(crate) fn on_member_leaving(world: &mut World, entity: Entity) {
    let Some(from) = world.get::<FromGroup>(entity).copied() else {
        return;
    };

    let key = (from.kind, from.config_id);
    let Some(mut members) = world.get_mut::<GroupMembers>(from.group) else {
        return;
    };

    if members.0.get(&key) != Some(&entity) {
        return;
    }

    members.0.remove(&key);
    crate::records::record_deleted(world, from);
}

/// Counts the members entering each player's view.
pub(crate) fn on_members_entered_view(world: &mut World, uid: Uid, entities: &[Entity]) {
    for (group, count) in groups_of(world, entities) {
        let Some(mut viewers) = world.get_mut::<GroupViewers>(group) else {
            continue;
        };

        let seen = viewers.0.get(&uid).copied();
        *viewers.0.entry(uid).or_default() += count;
        match seen {
            None => crate::challenge::on_group_enter_player_view(world, group, uid),
            Some(0) => crate::challenge::show_running(world, group, uid),
            Some(_) => {}
        }
    }
}

/// A player saw the last of the group as that member left the world, not on their way off.
#[derive(Clone, Debug)]
pub(crate) struct LastSightGone {
    group: Entity,
    uid: Uid,
    /// The `trans_no`s at the loss, as the death's own action may begin another challenge.
    challenges: Vec<String>,
}

impl Event for LastSightGone {}

/// The uid leaves `GroupViewers` once its last member left that view.
///
/// A dead member leaves ahead of its die event, which may still win a challenge, so that waits.
pub(crate) fn on_members_left_view(world: &mut World, uid: Uid, entities: &[Entity]) {
    for (group, count) in groups_of(world, entities) {
        let Some(mut viewers) = world.get_mut::<GroupViewers>(group) else {
            continue;
        };

        let Some(seen) = viewers.0.get_mut(&uid) else {
            continue;
        };

        *seen = seen.saturating_sub(count);
        if *seen != 0 {
            continue;
        }

        if entities.iter().any(|entity| is_gone(world, group, *entity)) {
            let challenges = crate::challenge::trans_nos(world, group);
            emit(world, LastSightGone { group, uid, challenges });
        } else {
            exit_view(world, group, uid, &[]);
        }
    }
}

/// Whether `entity` was a member of `group` that already left it, as a despawn does first.
fn is_gone(world: &World, group: Entity, entity: Entity) -> bool {
    let from = world.get::<FromGroup>(entity);
    let Some(from) = from.filter(|from| from.group == group) else {
        return false;
    };
    let listed = world
        .get::<GroupMembers>(group)
        .and_then(|members| members.get(from.kind, from.config_id));

    listed != Some(entity)
}

pub(crate) fn on_last_sight_gone(world: &mut World, gone: &LastSightGone) {
    let begun_since = crate::challenge::begun_since(world, gone.group, &gone.challenges);
    exit_view(world, gone.group, gone.uid, &begun_since);
}

/// React: runs the exits whose event a signal queue clear dropped.
pub(crate) fn finish_dropped_exits(
    world: &mut World,
    groups: &mut QueryState<(Entity, &Group, &GroupViewers)>,
    mut handled_clears: Local<u64>,
) {
    let queue = world.resource::<SignalQueue>();
    let clears = queue.clears();
    // An exit queued since the clear still comes by its event.
    if *handled_clears == clears || !queue.is_empty() {
        return;
    }

    *handled_clears = clears;
    let mut waiting: Vec<(SceneId, GroupId, Entity)> = groups
        .iter(world)
        .filter(|(_, _, viewers)| viewers.0.values().any(|seen| *seen == 0))
        .map(|(entity, group, _)| (group.scene_id, group.key.group, entity))
        .collect();
    // The exits raise events, whose order can't be the query's.
    waiting.sort_unstable();
    for (_, _, group) in waiting {
        finish_exits(world, group);
    }
}

/// Runs the exits of a group that no event will, as before it unloads.
pub(crate) fn finish_exits(world: &mut World, group: Entity) {
    let viewers: Vec<Uid> = world
        .get::<GroupViewers>(group)
        .map(|viewers| viewers.uids().collect())
        .unwrap_or_default();
    for uid in viewers {
        exit_view(world, group, uid, &[]);
    }
}

/// Does nothing for a player who sees a member of the group again.
///
/// The challenges in `spared` run on.
fn exit_view(world: &mut World, group: Entity, uid: Uid, spared: &[ChallengeIndex]) {
    let Some(viewers) = world.get::<GroupViewers>(group) else {
        return;
    };

    if viewers.0.get(&uid) != Some(&0) {
        return;
    }

    let before = viewers.0.len();
    crate::challenge::on_group_exit_player_view(world, group, uid, before, spared);
    if let Some(mut viewers) = world.get_mut::<GroupViewers>(group) {
        viewers.0.remove(&uid);
    }
}

fn groups_of(world: &World, entities: &[Entity]) -> BTreeMap<Entity, u32> {
    let mut groups = BTreeMap::new();
    for entity in entities {
        if let Some(from) = world.get::<FromGroup>(*entity) {
            *groups.entry(from.group).or_default() += 1;
        }
    }

    groups
}

#[cfg(test)]
mod tests {
    use open_shen_types::Vec3;

    use super::*;
    use crate::testing::{Harness, OWNER, Setup};

    const GROUP: &str = r#"
gadgets = { { config_id = 1, gadget_id = 1, pos = { x = 150, y = 0, z = 150 }, level = 1 } }
init_config = { suite = 1 }
suites = { { gadgets = { 1 }, rand_weight = 100 } }
"#;

    #[test]
    fn a_player_leaves_group_viewers_when_its_last_member_leaves_view() {
        let setup = Setup {
            groups: &[(7, Vec3::new(150.0, 0.0, 150.0), GROUP)],
            ..Setup::default()
        };

        let mut harness = Harness::new(setup);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::new(150.0, 0.0, 150.0));
        let avatar = harness.avatar(OWNER, scene, Vec3::new(150.0, 0.0, 150.0));
        harness.tick();
        let group = harness.group(scene, 7).expect("loaded around the anchor");
        let viewers = |harness: &Harness| -> Vec<Uid> {
            harness
                .world
                .get::<GroupViewers>(group)
                .unwrap()
                .uids()
                .collect()
        };

        assert_eq!(viewers(&harness), [OWNER]);
        harness.walk(avatar, Vec3::new(1900.0, 0.0, 1900.0));
        assert!(viewers(&harness).is_empty());
    }
}
