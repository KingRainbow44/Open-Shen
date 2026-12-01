use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::CanUseSkillNotify;
use open_shen_types::AvatarId;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::team::entities::TeamEntity;
use tracing::{debug, warn};

use crate::grant::{Wanted, avatar_wanted, entries_wanted, reconcile};
use crate::instance::{Abilities, Origin};
use crate::sync::send_ability_change;
use crate::team::server_entity_wanted;

/// Official `PlayerAbilityGroupComp` picks the filter per call, not from `abilityGroupTargetType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupTarget {
    /// The none filter: every avatar of the player.
    Avatars,
    Team,
}

/// Names already warned about, so a group the pack lacks warns once per world.
#[derive(Resource, Default)]
struct MissingGroups(BTreeSet<String>);

/// On the player, runtime only: official `PlayerAbilityGroupComp` saves nothing.
#[derive(Component, Clone, Debug, Default)]
pub struct AbilityGroups {
    avatars: BTreeSet<String>,
    team: BTreeSet<String>,
    /// Official `filter_avatar_group_map_`: kept across team changes and scene entries.
    by_avatar: BTreeMap<AvatarId, BTreeSet<String>>,
}

impl AbilityGroups {
    pub fn held(&self, target: GroupTarget) -> &BTreeSet<String> {
        match target {
            GroupTarget::Avatars => &self.avatars,
            GroupTarget::Team => &self.team,
        }
    }

    pub fn held_for(&self, avatar_id: AvatarId) -> Option<&BTreeSet<String>> {
        self.by_avatar.get(&avatar_id)
    }

    fn held_mut(&mut self, target: GroupTarget) -> &mut BTreeSet<String> {
        match target {
            GroupTarget::Avatars => &mut self.avatars,
            GroupTarget::Team => &mut self.team,
        }
    }
}

/// Official `addNoneFilterAbilityGroup` or `addTeamAbilityGroup` over the list, then one
/// `tryRefreshAbilityGroup`; false when no name was added (empty, unknown or already held).
pub fn attach_ability_groups<'a>(
    world: &mut World,
    player: Entity,
    target: GroupTarget,
    names: impl IntoIterator<Item = &'a str>,
) -> bool {
    let mut added = false;
    for name in names {
        if !in_pack(world, name) {
            continue;
        }
        let mut entity = world.entity_mut(player);
        let mut groups = entity.entry::<AbilityGroups>().or_default().into_mut();
        if groups.held_mut(target).insert(name.to_owned()) {
            added = true;
        } else {
            debug!("ability group {name} is already held, not attached again");
        }
    }

    if added {
        refresh(world, player, target);
    }
    added
}

/// Official `delNoneFilterAbilityGroup` or `delTeamAbilityGroup` over the list, then one refresh;
/// false when none was held.
pub fn detach_ability_groups<'a>(
    world: &mut World,
    player: Entity,
    target: GroupTarget,
    names: impl IntoIterator<Item = &'a str>,
) -> bool {
    let Some(mut groups) = world.get_mut::<AbilityGroups>(player) else {
        return false;
    };
    let mut removed = false;
    for name in names {
        removed |= groups.held_mut(target).remove(name);
    }

    if removed {
        refresh(world, player, target);
    }
    removed
}

/// Official `addAvatarFilterAbilityGroup` (never duplicating) over each pair, then one refresh;
/// false when none was added.
pub fn attach_avatar_ability_groups<'a>(
    world: &mut World,
    player: Entity,
    groups: impl IntoIterator<Item = (AvatarId, &'a str)>,
) -> bool {
    let mut added = false;
    for (avatar_id, name) in groups {
        if !in_pack(world, name) {
            continue;
        }
        let mut entity = world.entity_mut(player);
        let mut groups = entity.entry::<AbilityGroups>().or_default().into_mut();
        let held = groups.by_avatar.entry(avatar_id).or_default();
        if held.insert(name.to_owned()) {
            added = true;
        } else {
            debug!("ability group {name} is already held for {avatar_id:?}, not attached again");
        }
    }

    if added {
        refresh(world, player, GroupTarget::Avatars);
    }

    added
}

/// Official `delAvatarFilterAbilityGroup` over each pair, then one refresh; false when none was held.
pub fn detach_avatar_ability_groups<'a>(
    world: &mut World,
    player: Entity,
    groups: impl IntoIterator<Item = (AvatarId, &'a str)>,
) -> bool {
    let Some(mut held) = world.get_mut::<AbilityGroups>(player) else {
        return false;
    };
    let mut removed = false;
    for (avatar_id, name) in groups {
        let Some(names) = held.by_avatar.get_mut(&avatar_id) else {
            continue;
        };
        removed |= names.remove(name);
        if names.is_empty() {
            held.by_avatar.remove(&avatar_id);
        }
    }

    if removed {
        refresh(world, player, GroupTarget::Avatars);
    }

    removed
}

/// False for a name the pack lacks, warned about once per world.
fn in_pack(world: &mut World, name: &str) -> bool {
    let data = world.resource::<GameData>().0.clone();
    if data.avatar().ability_groups.get(name).is_some() {
        return true;
    }

    let missing = &mut world.get_resource_or_init::<MissingGroups>().0;
    if missing.insert(name.to_owned()) {
        warn!("ability group {name:?} is not in the pack, not attached");
    }

    false
}

/// The held groups' target abilities in group name order; a group the pack lacks gives none.
pub(crate) fn group_wanted(world: &World, player: Entity, target: GroupTarget) -> Vec<Wanted> {
    let Some(groups) = world.get::<AbilityGroups>(player) else {
        return Vec::new();
    };
    names_wanted(world, groups.held(target))
}

/// Official `fillTargetAbilityAndTalentVecFromMap`: the id's own groups, then the none filter's.
pub(crate) fn avatar_group_wanted(
    world: &World,
    player: Entity,
    avatar_id: AvatarId,
) -> Vec<Wanted> {
    let Some(groups) = world.get::<AbilityGroups>(player) else {
        return Vec::new();
    };
    let own = groups.held_for(avatar_id);
    let shared = groups.avatars.iter();
    let shared = shared.filter(|name| own.is_none_or(|own| !own.contains(*name)));

    names_wanted(world, own.into_iter().flatten().chain(shared))
}

/// A group the pack lacks gives none.
fn names_wanted<'a>(world: &World, names: impl IntoIterator<Item = &'a String>) -> Vec<Wanted> {
    let data = world.resource::<GameData>().0.clone();
    let mut wanted = Vec::new();
    for name in names {
        if let Some(group) = data.avatar().ability_groups.get(name) {
            wanted.extend(entries_wanted(&group.target_abilities, Origin::Group));
        }
    }

    wanted
}

/// Official `tryRefreshAbilityGroup`: rebuilds the target's embryos, as `sync_granted_abilities`.
fn refresh(world: &mut World, player: Entity, target: GroupTarget) {
    let entities = match target {
        GroupTarget::Avatars => avatars_of(world, player),
        GroupTarget::Team => teams_of(world, player),
    };
    for entity in entities {
        let wanted = match target {
            GroupTarget::Avatars => avatar_wanted(world, entity),
            GroupTarget::Team => server_entity_wanted(world, entity, ServerEntity::Team),
        };
        let changed = reconcile(world, entity, &wanted);
        // Official needs only an entity id, so an avatar fielded before its client init hears it.
        if changed && world.get::<InScene>(entity).is_some() {
            send_ability_change(world, entity);
        }
    }
}

/// An avatar not yet synced reads the groups on its first sync, so it is left alone.
fn avatars_of(world: &World, player: Entity) -> Vec<Entity> {
    let Some(children) = world.get::<Children>(player) else {
        return Vec::new();
    };
    children
        .iter()
        .copied()
        .filter(|&child| {
            world.get::<Avatar>(child).is_some() && world.get::<Abilities>(child).is_some()
        })
        .collect()
}

pub(crate) fn teams_of(world: &World, player: Entity) -> Vec<Entity> {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Vec::new();
    };
    let Some(mut teams) = world.try_query::<(Entity, &TeamEntity)>() else {
        return Vec::new();
    };
    teams
        .iter(world)
        .filter(|(_, team)| team.owner == uid)
        .map(|(team, _)| team)
        .collect()
}

/// On the player, runtime only: official `PlayerAvatarComp` saves no flag, so a login allows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillLock {
    pub allowed: bool,
}

impl Default for SkillLock {
    fn default() -> Self {
        Self { allowed: true }
    }
}

/// Official `setIsAllowUseSkill`: false and nothing sent when the flag already matches.
pub fn set_allow_use_skill(world: &mut World, player: Entity, allowed: bool) -> bool {
    let current = world.get::<SkillLock>(player).copied().unwrap_or_default();
    if current.allowed == allowed {
        return false;
    }
    world.entity_mut(player).insert(SkillLock { allowed });

    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        let notify = CanUseSkillNotify {
            is_can_use_skill: allowed,
            ..CanUseSkillNotify::default()
        };
        send(world, Recipient::Player(uid), notify);
    }
    true
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::{AbilityChangeNotify, AbilityControlBlock};
    use open_shen_types::{AbilityHash, Vec3};
    use open_shen_world_scene::info::ServerEntity;
    use open_shen_world_scene::team::sync_player_team;

    use super::*;
    use crate::instance::{Abilities, InitState, Origin};
    use crate::team::init_server_entity_abilities;
    use crate::testing::{
        AVATAR, AVATAR_GROUP, AVATAR_GROUP_ABILITY, GUEST, Harness, OWNER, TEAM_ABILITY,
        TEAM_GROUP, TEAM_GROUP_ABILITY,
    };

    fn held(harness: &Harness, entity: Entity) -> Vec<(AbilityHash, Origin)> {
        harness
            .world
            .get::<Abilities>(entity)
            .unwrap()
            .iter()
            .map(|instance| (instance.config.hash, instance.origin))
            .collect()
    }

    fn holds(harness: &Harness, entity: Entity, ability: AbilityHash) -> bool {
        held(harness, entity).contains(&(ability, Origin::Group))
    }

    #[test]
    fn attaching_an_avatar_group_adds_its_abilities_to_every_avatar_of_the_player() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let current = harness.enter(OWNER, scene, Vec3::ZERO);
        let benched = harness.off_field_avatar(OWNER, scene);
        let guest = harness.enter(GUEST, scene, Vec3::ZERO);
        let player = harness.player(OWNER);

        assert!(attach_ability_groups(
            &mut harness.world,
            player,
            GroupTarget::Avatars,
            [AVATAR_GROUP]
        ));
        let later = harness.avatar(OWNER);

        assert!(holds(&harness, current, AVATAR_GROUP_ABILITY));
        assert!(holds(&harness, benched, AVATAR_GROUP_ABILITY));
        assert!(holds(&harness, later, AVATAR_GROUP_ABILITY));
        assert!(!holds(&harness, guest, AVATAR_GROUP_ABILITY));
    }

    #[test]
    fn attaching_a_team_group_adds_its_abilities_to_the_team_entity() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        let player = harness.player(OWNER);

        assert!(attach_ability_groups(
            &mut harness.world,
            player,
            GroupTarget::Team,
            [TEAM_GROUP]
        ));

        let team_held = held(&harness, team);
        assert_eq!(team_held[0].0, TEAM_ABILITY);
        assert_eq!(team_held[1], (TEAM_GROUP_ABILITY, Origin::Group));
        assert!(!holds(&harness, avatar, TEAM_GROUP_ABILITY));
    }

    #[test]
    fn an_unknown_or_held_group_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let world = &mut harness.world;

        assert!(!attach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            [""]
        ));
        assert!(!attach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            ["Nope"]
        ));
        assert!(attach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            [AVATAR_GROUP]
        ));
        assert!(!attach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            [AVATAR_GROUP]
        ));
        assert!(!detach_ability_groups(
            world,
            player,
            GroupTarget::Team,
            [AVATAR_GROUP]
        ));
        assert!(detach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            [AVATAR_GROUP]
        ));
        assert!(!detach_ability_groups(
            world,
            player,
            GroupTarget::Avatars,
            [AVATAR_GROUP]
        ));
    }

    #[test]
    fn a_team_group_change_tells_the_team_owner() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        let team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);
        harness.world.get_mut::<Abilities>(team).unwrap().init = InitState::Finished;
        let player = harness.player(OWNER);

        attach_ability_groups(&mut harness.world, player, GroupTarget::Team, [TEAM_GROUP]);

        let sent = harness.sent::<AbilityChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert_eq!(sent[0].1.entity_id, harness.entity_id(team));
    }

    #[test]
    fn detaching_removes_the_abilities_and_notifies_only_the_owner() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.enter(GUEST, scene, Vec3::ZERO);
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;
        let player = harness.player(OWNER);
        let groups = GroupTarget::Avatars;
        attach_ability_groups(&mut harness.world, player, groups, [AVATAR_GROUP]);
        assert_eq!(harness.sent::<AbilityChangeNotify>().len(), 1);

        assert!(detach_ability_groups(
            &mut harness.world,
            player,
            groups,
            [AVATAR_GROUP]
        ));

        assert!(!holds(&harness, avatar, AVATAR_GROUP_ABILITY));
        let sent = harness.sent::<AbilityChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert_eq!(sent[0].1.entity_id, harness.entity_id(avatar));
    }

    #[test]
    fn a_list_of_groups_refreshes_each_avatar_once() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.world.get_mut::<Abilities>(avatar).unwrap().init = InitState::Finished;
        let player = harness.player(OWNER);
        let groups = GroupTarget::Avatars;
        let names = [AVATAR_GROUP, "Nope", TEAM_GROUP];

        assert!(attach_ability_groups(
            &mut harness.world,
            player,
            groups,
            names
        ));
        assert!(holds(&harness, avatar, AVATAR_GROUP_ABILITY));
        assert!(holds(&harness, avatar, TEAM_GROUP_ABILITY));
        assert_eq!(harness.sent::<AbilityChangeNotify>().len(), 1);

        assert!(detach_ability_groups(
            &mut harness.world,
            player,
            groups,
            names
        ));
        assert!(!holds(&harness, avatar, AVATAR_GROUP_ABILITY));
        assert!(!holds(&harness, avatar, TEAM_GROUP_ABILITY));
        assert_eq!(harness.sent::<AbilityChangeNotify>().len(), 1);
    }

    /// Each team update's joiner entry or ability change: recipient, entity id, holds the group.
    fn group_sends(harness: &mut Harness, joiner: u32) -> Vec<(Option<Recipient>, u32, bool)> {
        let holds = |block: Option<AbilityControlBlock>| {
            block.is_some_and(|block| {
                block
                    .ability_embryo_list
                    .iter()
                    .any(|embryo| embryo.ability_name_hash == AVATAR_GROUP_ABILITY.0)
            })
        };
        let sent = harness.world.resource_mut::<Outbox>().take();

        sent.into_iter()
            .filter_map(|outbound| match outbound.packet {
                Packet::SceneTeamUpdateNotify(update) => {
                    let entry = update
                        .scene_team_avatar_list
                        .into_iter()
                        .find(|entry| entry.entity_id == joiner)?;
                    Some((None, joiner, holds(entry.ability_control_block)))
                }
                Packet::AbilityChangeNotify(change) => {
                    let held = holds(change.ability_control_block);
                    Some((Some(outbound.to), change.entity_id, held))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_group_attached_after_a_swap_reaches_the_avatar_that_joined() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        let current = harness.enter(OWNER, scene, Vec3::ZERO);
        harness.world.get_mut::<Abilities>(current).unwrap().init = InitState::Finished;
        let joiner = harness.avatar(OWNER);
        let player = harness.player(OWNER);
        let team = ActiveTeam {
            avatars: vec![current, joiner],
            current: joiner,
        };
        harness.world.entity_mut(player).insert(team);
        harness.clear_sent();

        sync_player_team(&mut harness.world, player);
        let groups = GroupTarget::Avatars;
        attach_ability_groups(&mut harness.world, player, groups, [AVATAR_GROUP]);

        let owner = || Some(Recipient::Player(OWNER));
        let joiner = harness.entity_id(joiner);
        let expected = [
            (None, joiner, false),
            (owner(), harness.entity_id(current), true),
            (owner(), joiner, true),
        ];
        assert_eq!(group_sends(&mut harness, joiner), expected);
    }

    #[test]
    fn a_team_entity_spawned_later_holds_the_team_groups() {
        let mut harness = Harness::new();
        let scene = harness.big_world();
        harness.enter(OWNER, scene, Vec3::ZERO);
        let player = harness.player(OWNER);
        attach_ability_groups(&mut harness.world, player, GroupTarget::Team, [TEAM_GROUP]);

        let team = harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut harness.world, team, ServerEntity::Team);

        assert!(holds(&harness, team, TEAM_GROUP_ABILITY));
    }

    const OTHER_AVATAR: AvatarId = AvatarId(10000033);

    fn count(harness: &Harness, entity: Entity, ability: AbilityHash) -> usize {
        let held = held(harness, entity);
        held.iter().filter(|(hash, _)| *hash == ability).count()
    }

    /// Owner's field avatar of `AVATAR`, a benched one of `OTHER_AVATAR`, and a guest's.
    fn mixed_team(harness: &mut Harness) -> (Entity, Entity, Entity) {
        let scene = harness.big_world();
        let current = harness.enter(OWNER, scene, Vec3::ZERO);
        let benched = harness.off_field_avatar(OWNER, scene);
        let other = Avatar {
            avatar_id: OTHER_AVATAR,
        };
        harness.world.entity_mut(benched).insert(other);
        let guest = harness.enter(GUEST, scene, Vec3::ZERO);
        harness.settle();

        (current, benched, guest)
    }

    #[test]
    fn an_avatar_group_reaches_only_the_avatars_of_its_id() {
        let mut harness = Harness::new();
        let (current, benched, guest) = mixed_team(&mut harness);
        let player = harness.player(OWNER);

        assert!(attach_avatar_ability_groups(
            &mut harness.world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));
        let later = harness.avatar(OWNER);

        assert!(holds(&harness, current, AVATAR_GROUP_ABILITY));
        assert!(holds(&harness, later, AVATAR_GROUP_ABILITY));
        assert!(!holds(&harness, benched, AVATAR_GROUP_ABILITY));
        assert!(!holds(&harness, guest, AVATAR_GROUP_ABILITY));
        let groups = harness.world.get::<AbilityGroups>(player).unwrap();
        assert!(groups.held(GroupTarget::Avatars).is_empty());
    }

    #[test]
    fn an_avatar_group_survives_the_avatars_scene_entry() {
        let mut harness = Harness::new();
        let (current, _, _) = mixed_team(&mut harness);
        let player = harness.player(OWNER);
        attach_avatar_ability_groups(&mut harness.world, player, [(AVATAR, AVATAR_GROUP)]);

        crate::init::rebuild_abilities(&mut harness.world, current);

        assert!(holds(&harness, current, AVATAR_GROUP_ABILITY));
    }

    #[test]
    fn a_held_or_unknown_avatar_group_is_refused() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);
        let world = &mut harness.world;

        assert!(!attach_avatar_ability_groups(
            world,
            player,
            [(AVATAR, "Nope")]
        ));
        assert!(attach_avatar_ability_groups(
            world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));
        assert!(!attach_avatar_ability_groups(
            world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));
        assert!(!detach_avatar_ability_groups(
            world,
            player,
            [(OTHER_AVATAR, AVATAR_GROUP)]
        ));
        assert!(detach_avatar_ability_groups(
            world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));
        assert!(!detach_avatar_ability_groups(
            world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));
        let groups = world.get::<AbilityGroups>(player).unwrap();
        assert_eq!(groups.held_for(AVATAR), None);
    }

    #[test]
    fn detaching_an_avatar_group_removes_only_that_ids_abilities() {
        let mut harness = Harness::new();
        let (current, benched, _) = mixed_team(&mut harness);
        let player = harness.player(OWNER);
        let both = [(AVATAR, AVATAR_GROUP), (OTHER_AVATAR, AVATAR_GROUP)];
        attach_avatar_ability_groups(&mut harness.world, player, both);
        assert!(holds(&harness, benched, AVATAR_GROUP_ABILITY));

        assert!(detach_avatar_ability_groups(
            &mut harness.world,
            player,
            [(AVATAR, AVATAR_GROUP)]
        ));

        assert!(!holds(&harness, current, AVATAR_GROUP_ABILITY));
        assert!(holds(&harness, benched, AVATAR_GROUP_ABILITY));
    }

    #[test]
    fn a_group_held_by_both_filters_gives_its_abilities_once() {
        let mut harness = Harness::new();
        let (current, _, _) = mixed_team(&mut harness);
        let player = harness.player(OWNER);
        let groups = GroupTarget::Avatars;
        attach_ability_groups(&mut harness.world, player, groups, [AVATAR_GROUP]);

        attach_avatar_ability_groups(&mut harness.world, player, [(AVATAR, AVATAR_GROUP)]);
        assert_eq!(count(&harness, current, AVATAR_GROUP_ABILITY), 1);

        detach_ability_groups(&mut harness.world, player, groups, [AVATAR_GROUP]);
        assert_eq!(count(&harness, current, AVATAR_GROUP_ABILITY), 1);
    }

    #[test]
    fn a_new_player_is_allowed_to_use_skills() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        assert!(!set_allow_use_skill(&mut harness.world, player, true));
        assert!(harness.sent::<CanUseSkillNotify>().is_empty());
    }

    #[test]
    fn setting_the_same_skill_lock_value_sends_nothing() {
        let mut harness = Harness::new();
        let player = harness.player(OWNER);

        assert!(set_allow_use_skill(&mut harness.world, player, false));
        assert!(!set_allow_use_skill(&mut harness.world, player, false));

        let sent = harness.sent::<CanUseSkillNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(OWNER));
        assert!(!sent[0].1.is_can_use_skill);
    }
}
