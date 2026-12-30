//! The scene team: on-field avatars, the current one, the team and mp level entities.

pub mod entities;
pub mod notify;

use std::collections::BTreeMap;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::VisionType;
use open_shen_types::{EntityCategory, EntityId, Guid, Uid};
use tracing::debug;

use crate::aoi::{Eye, SceneSight, Visibility, set_visibility};
use crate::authority::AuthorityRule;
use crate::enter::ScenePresence;
use crate::enter::membership::{reserve_gun_ids, reserve_weapon_ids, take_off_field};
use crate::enter::transfer::Entering;
use crate::entity::{
    Motion, SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, hide_avatar,
    spawn_entities,
};
use crate::error::SceneError;
use crate::events::{AvatarSwitched, SceneTeamChanged};
use crate::ids::{EntityIdAlloc, InScene};
use crate::info::{mark_resonances_shown, run_team_changed, run_team_updated};
use crate::kind::SceneKind;
use crate::team::notify::scene_team_update;
use crate::world::{WorldMode, WorldState};

/// On the shared avatar entity while it is in its owner's scene team.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnField {
    pub slot: u8,
    pub weapon_id: EntityId,
}

/// The entity ids of the guns a fielded shooter carries, by the gun's guid.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct GunIds(pub BTreeMap<Guid, EntityId>);

/// The avatar the player controls: the only one of its team shown in sight.
#[derive(Component, Clone, Copy, Debug)]
pub struct CurrentAvatar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Yes,
    No,
}

/// On a co-op guest from its arrival until its `join_scene`.
///
/// Field sizes leave it out till then.
#[derive(Component, Clone, Copy, Debug)]
pub struct Unentered;

/// The player count every field size reads.
///
/// Only the scene team's players count.
pub fn field_players(world: &World) -> u32 {
    let players = world.resource::<PlayerIndex>().iter();
    let entered = players
        .filter(|&(_, player)| world.get::<Unentered>(player).is_none())
        .count();

    u32::try_from(entered).unwrap_or(u32::MAX)
}

/// `field_players` with `player` counted even on its way in, as its own share must count it.
pub fn field_players_counting(world: &World, player: Entity) -> u32 {
    let unentered = world.get::<Unentered>(player).is_some();
    field_players(world).saturating_add(u32::from(unentered))
}

/// Solo is 10 so a quest's trial joins as a fifth avatar.
pub const fn allowed_avatars(players: u32, host: Host) -> u32 {
    match (players, host) {
        (0 | 1, _) => 10,
        (2, _) | (3, Host::Yes) => 2,
        _ => 1,
    }
}

/// Hide and seek fields one avatar per player.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SingleAvatarMode(pub bool);

/// 1 in `SingleAvatarMode`, else `allowed_avatars`.
pub fn allowed_avatars_now(world: &World, players: u32, host: Host) -> u32 {
    let single = world.get_resource::<SingleAvatarMode>();
    if single.is_some_and(|mode| mode.0) {
        return 1;
    }

    allowed_avatars(players, host)
}

/// Team order truncated to `allowed`.
///
/// A current avatar past the cut replaces the last kept one.
pub fn field_avatars(team: &[Entity], current: Entity, allowed: u32) -> Vec<Entity> {
    let allowed = usize::try_from(allowed).unwrap_or(usize::MAX);
    let mut kept: Vec<Entity> = team.iter().copied().take(allowed).collect();
    if !kept.contains(&current)
        && team.contains(&current)
        && let Some(last) = kept.last_mut()
    {
        *last = current;
    }

    kept
}

/// A leave never grows a field past this.
const GROWN_FIELD_MAX: u32 = 4;

/// The field kept in order, topped up from the team to `allowed` capped at four.
///
/// It never shrinks.
pub fn grown_field(field: &[Entity], team: &[Entity], allowed: u32) -> Vec<Entity> {
    let allowed = usize::try_from(allowed.min(GROWN_FIELD_MAX)).unwrap_or(usize::MAX);
    let mut grown = field.to_vec();
    for avatar in team {
        if grown.len() >= allowed {
            break;
        }
        if !grown.contains(avatar) {
            grown.push(*avatar);
        }
    }

    grown
}

/// Past `allowed`, the current avatar leads the rest.
pub fn resized_field(field: &[Entity], current: Entity, allowed: u32) -> Vec<Entity> {
    let allowed = usize::try_from(allowed).unwrap_or(usize::MAX);
    if field.len() <= allowed {
        return field.to_vec();
    }

    let lead = field.iter().copied().filter(|avatar| *avatar == current);
    let rest = field.iter().copied().filter(|avatar| *avatar != current);

    lead.chain(rest).take(allowed).collect()
}

/// In mp the held field survives a switch.
///
/// Mp switches only move the lead.
fn next_field(
    held: &[Entity],
    team: &[Entity],
    current: Entity,
    allowed: u32,
    in_mp: bool,
) -> Vec<Entity> {
    let full = usize::try_from(allowed)
        .unwrap_or(usize::MAX)
        .min(team.len());
    let keep = in_mp
        && held.len() >= full
        && held.contains(&current)
        && held.iter().all(|avatar| team.contains(avatar));
    if keep {
        return held.to_vec();
    }

    field_avatars(team, current, allowed)
}

/// The mp share, led by `current` if in it, else by its first.
pub(crate) fn entry_field(
    share: &[Entity],
    team: &[Entity],
    current: Entity,
    allowed: u32,
    in_mp: bool,
) -> (Vec<Entity>, Entity) {
    let full = usize::try_from(allowed)
        .unwrap_or(usize::MAX)
        .min(team.len());
    let fits = share.len() >= full && share.iter().all(|avatar| team.contains(avatar));

    match share.first() {
        Some(&first) if in_mp && fits => {
            let lead = if share.contains(&current) {
                current
            } else {
                first
            };
            (resized_field(share, lead, allowed), lead)
        }
        _ => (field_avatars(team, current, allowed), current),
    }
}

pub(crate) fn world_host(world: &World, uid: Uid) -> Host {
    if world.resource::<WorldState>().owner == uid {
        Host::Yes
    } else {
        Host::No
    }
}

/// A guest, or the host of a `Multi` world, even alone in it.
pub(crate) fn field_in_mp(world: &World, uid: Uid) -> bool {
    world_host(world, uid) == Host::No || world.resource::<WorldState>().mode == WorldMode::Multi
}

/// Resolves the player's avatar entities, sorted by slot.
pub fn on_field(world: &World, player: Entity) -> Vec<Entity> {
    let Some(mut query) = world.try_query::<(Entity, &OnField)>() else {
        return Vec::new();
    };

    let mut fielded: Vec<(u8, Entity)> = query
        .iter(world)
        .filter(|(avatar, _)| owner_of(world, *avatar).map(|(owner, _)| owner) == Some(player))
        .map(|(avatar, field)| (field.slot, avatar))
        .collect();
    fielded.sort_by_key(|(slot, _)| *slot);

    fielded.into_iter().map(|(_, avatar)| avatar).collect()
}

/// The new id for a field avatar's weapon.
///
/// Off the field, none.
pub fn renew_weapon_id(world: &mut World, avatar: Entity) -> Result<Option<EntityId>, SceneError> {
    let (Some(field), Some(in_scene)) = (
        world.get::<OnField>(avatar).copied(),
        world.get::<InScene>(avatar).copied(),
    ) else {
        return Ok(None);
    };

    let weapon_id = reserve_weapon_ids(world, in_scene.scene, 1)?[0];

    // A spawned weapon holds no reservation; its id frees when it despawns.
    if let Some(mut alloc) = world.get_mut::<EntityIdAlloc>(in_scene.scene) {
        alloc.release(field.weapon_id.index());
    }

    world
        .entity_mut(avatar)
        .insert(OnField { weapon_id, ..field });

    Ok(Some(weapon_id))
}

/// Gives a fielded shooter's new guns their ids, a gun it kept keeps its own.
pub fn renew_gun_ids(world: &mut World, avatar: Entity) -> Result<(), SceneError> {
    let in_scene = world.get::<InScene>(avatar).copied();
    match in_scene.filter(|_| world.get::<OnField>(avatar).is_some()) {
        Some(in_scene) => reserve_gun_ids(world, in_scene.scene, avatar),
        None => Ok(()),
    }
}

pub fn current_avatar(world: &World, player: Entity) -> Option<Entity> {
    on_field(world, player)
        .into_iter()
        .find(|avatar| world.get::<CurrentAvatar>(*avatar).is_some())
}

type TeamFilter = (Changed<ActiveTeam>, With<ScenePresence>, Without<Entering>);

/// Makes the field follow `ActiveTeam` for players in a scene.
///
/// Runs in `Phase::World`.
pub(crate) fn sync_scene_team(world: &mut World, changed: &mut QueryState<Entity, TeamFilter>) {
    let players: Vec<Entity> = changed.iter(world).collect();
    for player in players {
        sync_player_team(world, player);
    }
}

/// The field `ActiveTeam` asks for, now, sent in place.
pub fn sync_player_team(world: &mut World, player: Entity) {
    let (Some(team), Some(presence), Some(uid)) = (
        world.get::<ActiveTeam>(player).cloned(),
        world.get::<ScenePresence>(player).copied(),
        world.get::<PlayerUid>(player).map(|uid| uid.0),
    ) else {
        return;
    };

    let Some(team) = with_valid_current(team) else {
        return;
    };

    let (held, desired) = wanted_field(world, player, uid, &team);
    let old_current = current_avatar(world, player);
    if held == desired && old_current == Some(team.current) {
        return;
    }

    let base = pose_of(world, old_current);
    let joining: Vec<Entity> = desired
        .iter()
        .copied()
        .filter(|avatar| !held.contains(avatar))
        .collect();

    if let Err(error) = field_joiners(world, presence.scene, uid, &joining, base) {
        debug!("{uid}'s team change could not place its avatars: {error}");
        return;
    }

    for (slot, avatar) in desired.iter().enumerate() {
        if let Some(mut field) = world.get_mut::<OnField>(*avatar) {
            field.slot = u8::try_from(slot).expect("a field holds at most ten avatars");
        }
    }

    // Team changes swap silently; the client takes the lead from the scene team update.
    if old_current != Some(team.current) {
        let kind = if held == desired {
            VisionType::REPLACE
        } else {
            VisionType::REPLACE_NO_NOTIFY
        };
        switch_current(world, uid, old_current, team.current, base.0, kind);
    }

    if held == desired {
        return;
    }

    let leaving: Vec<Entity> = held
        .iter()
        .copied()
        .filter(|avatar| !desired.contains(avatar))
        .collect();
    retire_leavers(world, uid, presence.scene, &leaving);
}

/// The team with `current` reset to its first avatar when it is not a member.
///
/// `None` for a team with no avatars.
fn with_valid_current(mut team: ActiveTeam) -> Option<ActiveTeam> {
    let &first = team.avatars.first()?;
    if !team.avatars.contains(&team.current) {
        team.current = first;
    }

    Some(team)
}

/// The field now on the scene and the one the team asks for.
fn wanted_field(
    world: &World,
    player: Entity,
    uid: Uid,
    team: &ActiveTeam,
) -> (Vec<Entity>, Vec<Entity>) {
    let players = field_players(world);
    let host = world_host(world, uid);
    let in_mp = field_in_mp(world, uid);
    let allowed = allowed_avatars_now(world, players, host);
    let held = on_field(world, player);
    let desired = next_field(&held, &team.avatars, team.current, allowed, in_mp);

    (held, desired)
}

/// Where the current avatar stands, or the default pose with none.
fn pose_of(world: &World, avatar: Option<Entity>) -> (Transform, Motion) {
    avatar
        .and_then(|avatar| {
            Some((
                *world.get::<Transform>(avatar)?,
                *world.get::<Motion>(avatar)?,
            ))
        })
        .unwrap_or_default()
}

/// Takes the leaving avatars off the field and tells the team.
fn retire_leavers(world: &mut World, uid: Uid, scene: Entity, leaving: &[Entity]) {
    for avatar in leaving {
        take_off_field(world, *avatar, scene);
    }

    send_team_change(world, None);
    emit(world, SceneTeamChanged { uid });

    let replace = VisionContext { kind: VisionType::REPLACE, param: 0 };
    despawn_entities(world, leaving, replace);
}

/// The hooks, then the update to the world bar `except`.
///
/// Its avatars' lists are marked shown.
pub(crate) fn send_team_change(world: &mut World, except: Option<Uid>) {
    run_team_changed(world);
    let notify = scene_team_update(world);
    mark_resonances_shown(world);
    send(world, Recipient::World { except }, notify);
    run_team_updated(world);
}

/// A field cut for co-op grows from `team`.
pub fn grow_field(world: &mut World, player: Entity, team: &[Entity]) -> Option<Vec<Entity>> {
    let presence = world.get::<ScenePresence>(player).copied()?;
    let uid = world.get::<PlayerUid>(player)?.0;
    let host = world_host(world, uid);
    let in_mp = field_in_mp(world, uid);
    // A dungeon fields its own scene team, which a leave never tops up.
    if !in_mp || presence.kind == SceneKind::Dungeon || world.get::<Entering>(player).is_some() {
        return None;
    }

    let current = current_avatar(world, player)?;

    let held = on_field(world, player);
    let players = field_players(world);
    let allowed = allowed_avatars_now(world, players, host);
    let grown = grown_field(&held, team, allowed);
    if grown.len() == held.len() {
        return None;
    }

    let base = (
        world.get::<Transform>(current).copied().unwrap_or_default(),
        world.get::<Motion>(current).copied().unwrap_or_default(),
    );
    if let Err(error) = field_joiners(world, presence.scene, uid, &grown[held.len()..], base) {
        debug!("{uid}'s field could not grow back: {error}");
        return None;
    }

    for (slot, avatar) in grown.iter().enumerate() {
        if let Some(mut field) = world.get_mut::<OnField>(*avatar) {
            field.slot = u8::try_from(slot).expect("a field holds at most ten avatars");
        }
    }

    send_team_change(world, None);
    emit(world, SceneTeamChanged { uid });

    Some(grown)
}

/// Cuts the fields in `scene` past the count on an entry.
pub(crate) fn resize_fields(world: &mut World, scene: Entity) {
    let players: Vec<(Uid, Entity)> = world.resource::<PlayerIndex>().iter().collect();
    let count = field_players(world);
    for (uid, player) in players {
        resize_field(world, scene, uid, player, count);
    }
}

/// Mid-entry or elsewhere is skipped: the player's own `join_scene` or post-enter sync fits it.
fn resize_field(world: &mut World, scene: Entity, uid: Uid, player: Entity, players: u32) {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return;
    };

    if presence.scene != scene || world.get::<Entering>(player).is_some() {
        return;
    }

    let Some(current) = current_avatar(world, player) else {
        return;
    };

    let allowed = allowed_avatars_now(world, players, world_host(world, uid));
    let held = on_field(world, player);
    let kept = resized_field(&held, current, allowed);
    if kept.len() == held.len() {
        return;
    }

    for (slot, avatar) in kept.iter().enumerate() {
        if let Some(mut field) = world.get_mut::<OnField>(*avatar) {
            field.slot = u8::try_from(slot).expect("a field holds at most ten avatars");
        }
    }

    let leaving: Vec<Entity> = held
        .iter()
        .copied()
        .filter(|avatar| !kept.contains(avatar))
        .collect();
    let replace = VisionContext { kind: VisionType::REPLACE, param: 0 };
    despawn_entities(world, &leaving, replace);
    for avatar in &leaving {
        take_off_field(world, *avatar, presence.scene);
    }

    emit(world, SceneTeamChanged { uid });
}

fn field_joiners(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    joining: &[Entity],
    (transform, motion): (Transform, Motion),
) -> Result<(), SceneError> {
    if joining.is_empty() {
        return Ok(());
    }

    let weapons = reserve_weapon_ids(world, scene, joining.len())?;
    let specs = joining
        .iter()
        .map(|avatar| {
            let spec = SpawnSpec {
                scene,
                category: EntityCategory::Avatar,
                transform,
                visibility: Visibility::Hidden,
                authority: AuthorityRule::Owner(uid),
                id: SpawnId::Allocate,
            };
            (Some(*avatar), spec)
        })
        .collect();
    let replace = VisionContext { kind: VisionType::REPLACE, param: 0 };
    spawn_entities(world, specs, replace)?;

    for (avatar, weapon_id) in joining.iter().zip(weapons) {
        world
            .entity_mut(*avatar)
            .insert((motion, OnField { slot: u8::MAX, weapon_id }));
        reserve_gun_ids(world, scene, *avatar)?;
    }

    Ok(())
}

/// The old avatar leaves, the new one appears where it stood.
fn switch_current(
    world: &mut World,
    uid: Uid,
    old: Option<Entity>,
    new: Entity,
    at: Transform,
    kind: VisionType,
) {
    let old_in = old.and_then(|old| world.get::<InScene>(old).copied());
    let old_id = old_in.map(|in_scene| in_scene.id);
    if let (Some(old), Some(in_scene)) = (old, old_in)
        && let Some(mut sight) = world.get_mut::<SceneSight>(in_scene.scene)
        && let Eye::Room(room) = sight.eye(old, at.pos)
    {
        sight.move_room(new, room);
    }

    if let Some(old) = old {
        world.entity_mut(old).remove::<CurrentAvatar>();
        let replace = VisionContext { kind, param: 0 };
        hide_avatar(world, old, replace);
    }

    world.entity_mut(new).insert((CurrentAvatar, at));
    let replace = VisionContext { kind, param: old_id.map_or(0, |id| id.raw()) };
    set_visibility(world, new, Visibility::Always, replace);
    let guid = |avatar: Entity| world.get::<ObjectGuid>(avatar).map(|guid| guid.0);
    if let (Some(from), Some(to)) = (old.and_then(guid), guid(new)) {
        emit(world, AvatarSwitched { uid, from, to });
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        SceneEntityAppearNotify, SceneEntityDisappearNotify, SceneTeamAvatar,
        SceneTeamUpdateNotify, scene_entity_info,
    };
    use open_shen_types::Vec3;

    use super::*;
    use crate::aoi::PlayerView;
    use crate::enter::{TransferDest, TransferReason};
    use crate::info::InfoHooks;
    use crate::testing;
    use crate::world::{WorldMode, set_mode};

    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        (0..count).map(|_| world.spawn_empty().id()).collect()
    }

    #[test]
    fn allowed_avatars_matches_the_official_table() {
        assert_eq!(allowed_avatars(1, Host::Yes), 10);
        assert_eq!(allowed_avatars(2, Host::Yes), 2);
        assert_eq!(allowed_avatars(2, Host::No), 2);
        assert_eq!(allowed_avatars(3, Host::Yes), 2);
        assert_eq!(allowed_avatars(3, Host::No), 1);
        assert_eq!(allowed_avatars(4, Host::Yes), 1);
        assert_eq!(allowed_avatars(4, Host::No), 1);
    }

    #[test]
    fn single_avatar_mode_allows_one_avatar_whatever_the_player_count() {
        let mut world = World::new();
        assert_eq!(allowed_avatars_now(&world, 1, Host::Yes), 10);
        assert_eq!(allowed_avatars_now(&world, 2, Host::No), 2);

        world.insert_resource(SingleAvatarMode(true));
        assert_eq!(allowed_avatars_now(&world, 1, Host::Yes), 1);
        assert_eq!(allowed_avatars_now(&world, 2, Host::Yes), 1);

        world.insert_resource(SingleAvatarMode(false));
        assert_eq!(allowed_avatars_now(&world, 2, Host::Yes), 2);
    }

    #[test]
    fn renewing_a_weapon_id_reserves_a_new_one_and_frees_the_old() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let old = harness.world.get::<OnField>(avatar).unwrap().weapon_id;

        let new = renew_weapon_id(&mut harness.world, avatar).unwrap();

        let field = harness.world.get::<OnField>(avatar).unwrap();
        assert_eq!(new, Some(field.weapon_id));
        assert_ne!(field.weapon_id, old);
        assert_eq!(field.weapon_id.category(), Some(EntityCategory::Weapon));
        let alloc = harness.world.get::<EntityIdAlloc>(scene).unwrap();
        assert_eq!(alloc.reserved_len(), 1);

        harness.world.entity_mut(avatar).remove::<OnField>();
        assert_eq!(renew_weapon_id(&mut harness.world, avatar).unwrap(), None);
    }

    #[test]
    fn a_solo_trial_avatar_joins_a_full_team_as_a_fifth() {
        let team = entities(5);
        let field = field_avatars(&team, team[4], allowed_avatars(1, Host::Yes));
        assert_eq!(field, team);
    }

    #[test]
    fn field_avatars_keeps_the_current_avatar_when_truncating() {
        let team = entities(4);
        assert_eq!(field_avatars(&team, team[1], 4), team);
        assert_eq!(field_avatars(&team, team[1], 2), [team[0], team[1]]);
        assert_eq!(field_avatars(&team, team[3], 2), [team[0], team[3]]);
        assert_eq!(field_avatars(&team, team[2], 1), [team[2]]);
    }

    #[test]
    fn grown_field_keeps_the_field_order_and_tops_up_from_the_team() {
        let team = entities(4);
        let grown = grown_field(&[team[2]], &team, 4);
        assert_eq!(grown, [team[2], team[0], team[1], team[3]]);
        assert_eq!(grown_field(&[team[2]], &team, 2), [team[2], team[0]]);
        assert_eq!(
            grown_field(&[team[3], team[1]], &team, 2),
            [team[3], team[1]]
        );
        assert_eq!(grown_field(&[team[0]], &team[..1], 4), [team[0]]);
    }

    #[test]
    fn a_field_grown_back_solo_stops_at_four() {
        let avatars = entities(5);
        let selected = &avatars[1..];
        let co_op = [avatars[0], avatars[1]];

        let grown = grown_field(&co_op, selected, allowed_avatars(1, Host::Yes));

        assert_eq!(grown, avatars[..4]);
    }

    /// The owner's three-avatar field, cut to the current second one by three other players.
    fn shrunk_owner(harness: &mut testing::Harness) -> (Entity, Vec<Entity>) {
        let owner = harness.entered_owner();
        let mut team = on_field(&harness.world, owner);
        team.push(harness.team_avatar(harness.owner, 3));
        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: team.clone(), current: team[1] });
        harness.settle();
        let others: Vec<Entity> = (20..23).map(|uid| harness.add_player(Uid(uid))).collect();
        crate::enter::jump_in_place(&mut harness.world, owner).unwrap();
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);
        assert_eq!(on_field(&harness.world, owner), [team[1]]);
        for other in others {
            harness.world.despawn(other);
        }

        harness.clear_sent();

        (owner, team)
    }

    #[test]
    fn a_cut_field_grows_back_from_the_team_once_the_others_have_left() {
        let mut harness = testing::harness();
        let (owner, team) = shrunk_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);

        let grown = grow_field(&mut harness.world, owner, &team);

        assert_eq!(grown, Some(vec![team[1], team[0], team[2]]));
        assert_eq!(on_field(&harness.world, owner), [team[1], team[0], team[2]]);
        assert!(harness.world.get::<CurrentAvatar>(team[1]).is_some());
        let updates = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].0, Recipient::World { except: None });
        assert_eq!(updates[0].1.scene_team_avatar_list.len(), 3);
        assert_eq!(harness.events::<SceneTeamChanged>().len(), 1);
    }

    #[test]
    fn a_field_stays_cut_mid_entry_or_outside_multiplayer_mode() {
        let mut harness = testing::harness();
        let (owner, team) = shrunk_owner(&mut harness);

        assert_eq!(grow_field(&mut harness.world, owner, &team), None);
        assert_eq!(on_field(&harness.world, owner), [team[1]]);

        set_mode(&mut harness.world, WorldMode::Multi);
        crate::enter::jump_in_place(&mut harness.world, owner).unwrap();
        assert_eq!(grow_field(&mut harness.world, owner, &team), None);
        assert_eq!(on_field(&harness.world, owner), [team[1]]);
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
    }

    #[test]
    fn a_cut_field_grows_from_the_team_it_is_given_not_the_active_one() {
        let mut harness = testing::harness();
        let (owner, team) = shrunk_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![team[1]], current: team[1] });

        let grown = grow_field(&mut harness.world, owner, &[team[2], team[1]]);

        assert_eq!(grown, Some(vec![team[1], team[2]]));
        assert_eq!(on_field(&harness.world, owner), [team[1], team[2]]);
    }

    #[test]
    fn a_field_cut_in_a_dungeon_stays_cut() {
        let mut harness = testing::harness();
        let (owner, team) = shrunk_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let mut presence = harness.world.get_mut::<ScenePresence>(owner).unwrap();
        presence.kind = SceneKind::Dungeon;

        assert_eq!(grow_field(&mut harness.world, owner, &team), None);
        assert_eq!(on_field(&harness.world, owner), [team[1]]);
    }

    #[test]
    fn resized_field_leads_with_the_current_avatar_only_past_the_cut() {
        let team = entities(4);
        assert_eq!(resized_field(&team, team[2], 4), team);
        assert_eq!(resized_field(&team, team[2], 2), [team[2], team[0]]);
        assert_eq!(resized_field(&team, team[0], 2), [team[0], team[1]]);
        assert_eq!(resized_field(&team, team[3], 1), [team[3]]);
        assert_eq!(resized_field(&team[..2], team[1], 2), team[..2]);
    }

    /// The owner alone with a four-avatar field, the third avatar current.
    fn four_avatar_owner(harness: &mut testing::Harness) -> (Entity, Vec<Entity>) {
        let owner = harness.entered_owner();
        let mut team = on_field(&harness.world, owner);
        team.push(harness.team_avatar(harness.owner, 3));
        team.push(harness.team_avatar(harness.owner, 4));
        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: team.clone(), current: team[2] });
        harness.settle();
        assert_eq!(on_field(&harness.world, owner), team);

        (owner, team)
    }

    #[test]
    fn a_guest_joining_shrinks_the_host_team_to_two() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness.add_player(Uid(20));
        let changed = harness.events::<SceneTeamChanged>().len();
        harness.clear_sent();

        harness.arrive_until_init(Uid(20));

        assert_eq!(on_field(&harness.world, owner), [team[2], team[0]]);
        assert!(harness.world.get::<CurrentAvatar>(team[2]).is_some());
        for cut in [team[1], team[3]] {
            assert!(harness.world.get::<OnField>(cut).is_none());
            assert!(harness.world.get::<InScene>(cut).is_none());
        }

        let updates = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].0, Recipient::World { except: None });
        assert_eq!(updates[0].1.scene_team_avatar_list.len(), 4);
        let owner_uid = harness.owner;
        let events = harness.events::<SceneTeamChanged>();
        assert_eq!(events[changed..], [SceneTeamChanged { uid: owner_uid }]);
    }

    #[test]
    fn a_guest_on_its_way_in_cuts_no_field_until_its_scene_join() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        let guest = harness.add_player(Uid(20));
        harness.world.entity_mut(guest).insert(Unentered);

        crate::enter::jump_in_place(&mut harness.world, owner).unwrap();
        harness.ready_and_init(harness.owner);
        harness.done_and_post(harness.owner);
        assert_eq!(on_field(&harness.world, owner), team);
        assert_eq!(field_players(&harness.world), 1);

        set_mode(&mut harness.world, WorldMode::Multi);
        harness.arrive_until_init(Uid(20));
        assert!(harness.world.get::<Unentered>(guest).is_none());
        assert_eq!(on_field(&harness.world, owner), [team[2], team[0]]);
    }

    #[test]
    fn a_guest_on_its_way_in_counts_itself_for_its_own_share() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.world.entity_mut(guest).insert(Unentered);

        let players = field_players_counting(&harness.world, guest);
        assert_eq!(players, 2);
        assert_eq!(allowed_avatars(players, Host::No), 2);
        assert_eq!(
            field_players_counting(&harness.world, harness.player(harness.owner)),
            1
        );
    }

    #[test]
    fn a_guest_that_leaves_before_its_scene_join_cuts_no_field() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let guest = harness.add_player(Uid(20));
        harness.world.entity_mut(guest).insert(Unentered);
        harness.arrive(Uid(20));

        crate::enter::leave_world(&mut harness.world, guest);
        harness.world.despawn(guest);
        harness.settle();

        let mut unentered = harness.world.query::<&Unentered>();
        assert_eq!(unentered.iter(&harness.world).count(), 0);
        assert_eq!(field_players(&harness.world), 1);
        assert_eq!(on_field(&harness.world, owner), team);
    }

    #[test]
    fn a_refused_scene_join_leaves_the_guest_unentered() {
        let mut harness = testing::harness();
        four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let guest = harness.add_player(Uid(20));
        harness.world.entity_mut(guest).insert(Unentered);
        harness.arrive(Uid(20));
        let scene = harness.big_world();
        harness
            .world
            .entity_mut(scene)
            .insert(EntityIdAlloc::new(0));

        let joined = crate::enter::membership::join_scene(&mut harness.world, guest);

        assert!(joined.is_err());
        assert!(harness.world.get::<Unentered>(guest).is_some());
    }

    #[test]
    fn a_field_in_another_scene_is_left_for_its_own_entry_to_fit() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(owner, dungeon, TransferReason::DungeonEnter);
        harness.add_player(Uid(20));
        let changed = harness.events::<SceneTeamChanged>().len();

        harness.arrive_until_init(Uid(20));

        assert_eq!(on_field(&harness.world, owner), team);
        let owner_uid = harness.owner;
        let events = harness.events::<SceneTeamChanged>();
        assert!(!events[changed..].contains(&SceneTeamChanged { uid: owner_uid }));
    }

    #[test]
    fn a_switch_in_a_cut_field_keeps_its_members_and_order() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        assert_eq!(on_field(&harness.world, owner), [team[2], team[0]]);
        harness.clear_sent();

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = team[0];
        harness.settle();

        assert_eq!(on_field(&harness.world, owner), [team[2], team[0]]);
        assert!(harness.world.get::<CurrentAvatar>(team[0]).is_some());
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert!(!gone.is_empty());
        assert!(
            gone.iter()
                .all(|(_, n)| n.disappear_type == VisionType::REPLACE)
        );
        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert!(!shown.is_empty());
        assert!(
            shown
                .iter()
                .all(|(_, n)| n.appear_type == VisionType::REPLACE)
        );
    }

    #[test]
    fn a_switch_in_a_grown_field_keeps_its_order() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        crate::enter::leave_world(&mut harness.world, guest);
        harness.world.despawn(guest);
        grow_field(&mut harness.world, owner, &team);
        let grown = [team[2], team[0], team[1], team[3]];
        assert_eq!(on_field(&harness.world, owner), grown);
        harness.clear_sent();

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = team[0];
        harness.settle();

        assert_eq!(on_field(&harness.world, owner), grown);
        assert!(harness.world.get::<CurrentAvatar>(team[0]).is_some());
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
        assert_replace_pair(&mut harness);
    }

    #[test]
    fn a_switch_in_another_scene_keeps_a_field_past_the_count() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let dungeon = TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(owner, dungeon, TransferReason::DungeonEnter);
        harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        harness.clear_sent();

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = team[0];
        harness.settle();

        assert_eq!(on_field(&harness.world, owner), team);
        assert!(harness.world.get::<CurrentAvatar>(team[0]).is_some());
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
        assert_replace_pair(&mut harness);
    }

    fn assert_replace_pair(harness: &mut testing::Harness) {
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert!(!gone.is_empty());
        assert!(
            gone.iter()
                .all(|(_, n)| n.disappear_type == VisionType::REPLACE)
        );
        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert!(!shown.is_empty());
        assert!(
            shown
                .iter()
                .all(|(_, n)| n.appear_type == VisionType::REPLACE)
        );
    }

    #[test]
    fn next_field_keeps_the_held_field_in_multiplayer_and_follows_the_team_solo() {
        let team = entities(4);
        let cut = [team[2], team[0]];
        assert_eq!(next_field(&cut, &team, team[0], 2, true), cut);
        assert_eq!(
            next_field(&cut, &team, team[1], 2, true),
            [team[0], team[1]]
        );
        assert_eq!(
            next_field(&cut, &team[1..], team[2], 2, true),
            [team[1], team[2]]
        );
        assert_eq!(next_field(&cut, &team, team[0], 4, true), team);
        let grown = [team[2], team[0], team[1], team[3]];
        assert_eq!(next_field(&grown, &team, team[1], 4, true), grown);
        assert_eq!(next_field(&team, &team, team[3], 2, true), team);
        let reordered = [team[1], team[0], team[2], team[3]];
        assert_eq!(next_field(&team, &reordered, team[0], 4, true), team);
        assert_eq!(next_field(&team, &reordered, team[0], 4, false), reordered);
    }

    #[test]
    fn an_entry_keeps_the_share_led_by_its_first_when_the_current_avatar_is_outside_it() {
        let team = entities(4);
        let share = [team[2], team[0]];

        assert_eq!(
            entry_field(&share, &team, team[0], 2, true),
            (share.to_vec(), team[0])
        );
        assert_eq!(
            entry_field(&share, &team, team[1], 2, true),
            (share.to_vec(), team[2])
        );
        assert_eq!(
            entry_field(&share, &team, team[1], 1, true),
            (vec![team[2]], team[2])
        );
        assert_eq!(
            entry_field(&share, &team, team[0], 1, true),
            (vec![team[0]], team[0])
        );
    }

    #[test]
    fn an_entry_fields_the_team_solo_or_without_a_share_that_fits_it() {
        let team = entities(4);
        let share = [team[2], team[0]];
        let head = vec![team[0], team[1]];

        assert_eq!(
            entry_field(&share, &team, team[1], 2, false),
            (head.clone(), team[1])
        );
        assert_eq!(
            entry_field(&[], &team, team[0], 2, true),
            (head.clone(), team[0])
        );
        assert_eq!(
            entry_field(&share, &team[1..], team[1], 2, true).0,
            [team[1], team[2]]
        );
        assert_eq!(
            entry_field(&share, &team, team[0], 4, true),
            (team.clone(), team[0])
        );
    }

    #[test]
    fn a_field_mid_entry_is_left_for_its_own_entry_to_fit() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        harness.add_player(Uid(20));
        crate::enter::jump_in_place(&mut harness.world, owner).unwrap();

        harness.arrive_until_init(Uid(20));
        assert_eq!(on_field(&harness.world, owner), team);

        harness.ready_and_init(harness.owner);
        assert_eq!(on_field(&harness.world, owner), [team[0], team[2]]);
    }

    #[test]
    fn weapon_ids_are_allocated_with_avatars() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let field = on_field(&harness.world, owner);
        assert_eq!(field.len(), 2);
        let mut ids = Vec::new();
        for avatar in field {
            let on = *harness.world.get::<OnField>(avatar).unwrap();
            assert_eq!(on.weapon_id.category(), Some(EntityCategory::Weapon));
            ids.push(harness.world.get::<InScene>(avatar).unwrap().id.index());
            ids.push(on.weapon_id.index());
        }

        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
    }

    #[test]
    fn switching_sends_replace_disappear_then_appear_with_the_old_id() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let [first, second] = on_field(&harness.world, owner)[..] else {
            unreachable!()
        };

        let old_id = harness.world.get::<InScene>(first).unwrap().id.raw();
        let new_id = harness.world.get::<InScene>(second).unwrap().id.raw();
        harness.clear_sent();

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = second;
        harness.settle();

        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [old_id]);
        assert_eq!(gone[0].1.disappear_type, VisionType::REPLACE);
        let shown = harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].1.entity_list[0].entity_id, new_id);
        assert_eq!(shown[0].1.appear_type, VisionType::REPLACE);
        assert_eq!(shown[0].1.param, old_id);
        assert!(harness.world.get::<CurrentAvatar>(second).is_some());
        assert!(harness.world.get::<CurrentAvatar>(first).is_none());
        assert_eq!(harness.events::<AvatarSwitched>().len(), 1);
    }

    #[test]
    fn switching_runs_the_avatar_hidden_hooks_on_the_old_avatar() {
        #[derive(Resource, Default)]
        struct Hidden(Vec<(Entity, Option<Visibility>)>);

        fn record(world: &mut World, avatar: Entity) {
            let visibility = world.get::<Visibility>(avatar).copied();
            world.resource_mut::<Hidden>().0.push((avatar, visibility));
        }

        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let [first, second] = on_field(&harness.world, owner)[..] else {
            unreachable!()
        };

        harness.world.init_resource::<Hidden>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .avatar_hidden
            .push(record);

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = second;
        harness.settle();

        let hidden = &harness.world.resource::<Hidden>().0;
        assert_eq!(hidden, &[(first, Some(Visibility::Hidden))]);
    }

    #[test]
    fn a_switch_in_a_room_scene_keeps_the_room_of_the_old_avatar() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let room = TransferDest::Pos {
            scene_id: testing::ROOM,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(owner, room, TransferReason::TransPoint);
        let [first, second] = on_field(&harness.world, owner)[..] else {
            unreachable!()
        };

        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let mut sight = harness.world.get_mut::<SceneSight>(scene).unwrap();
        sight.move_room(first, 2);

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = second;
        harness.settle();
        harness.tick();

        let view = harness.world.get::<PlayerView>(owner).unwrap();
        assert_eq!(view.eye, Some(Eye::Room(2)));
    }

    #[test]
    fn a_pure_switch_sends_no_scene_team_update() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let second = on_field(&harness.world, owner)[1];
        harness.clear_sent();

        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = second;
        harness.settle();

        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
        assert!(harness.events::<SceneTeamChanged>().is_empty());
    }

    #[test]
    fn a_member_change_sends_one_scene_team_update() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let [first, second] = on_field(&harness.world, owner)[..] else {
            unreachable!()
        };

        let third = harness.team_avatar(harness.owner, 3);
        harness.clear_sent();

        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![third, first], current: first });
        harness.settle();

        let updates = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(updates.len(), 1);
        let listed: Vec<u64> = updates[0]
            .1
            .scene_team_avatar_list
            .iter()
            .map(|avatar| avatar.avatar_guid)
            .collect();
        let guid = |avatar: Entity| harness.world.get::<ObjectGuid>(avatar).unwrap().0.0;
        assert_eq!(listed, [guid(third), guid(first)]);
        assert!(harness.world.get::<InScene>(second).is_none());
        assert!(harness.world.get::<OnField>(second).is_none());
        assert_eq!(harness.world.get::<OnField>(third).unwrap().slot, 0);
        assert_eq!(on_field(&harness.world, owner), [third, first]);
        assert!(harness.sent::<SceneEntityAppearNotify>().is_empty());
    }

    #[test]
    fn removing_the_current_avatar_sends_one_scene_team_update_without_it() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let [first, second] = on_field(&harness.world, owner)[..] else {
            unreachable!()
        };

        harness.clear_sent();

        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![second], current: second });
        harness.settle();

        let updates = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(updates.len(), 1);
        let guid = |avatar: Entity| harness.world.get::<ObjectGuid>(avatar).unwrap().0.0;
        let listed: Vec<(u64, bool)> = updates[0]
            .1
            .scene_team_avatar_list
            .iter()
            .map(|avatar| (avatar.avatar_guid, avatar.is_player_cur_avatar))
            .collect();
        assert_eq!(listed, [(guid(second), true)]);
        assert!(harness.world.get::<InScene>(first).is_none());
        assert!(harness.world.get::<OnField>(first).is_none());
        assert_eq!(on_field(&harness.world, owner), [second]);
    }

    #[test]
    fn a_team_change_switches_the_current_avatar_without_replace_notifies() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let first = on_field(&harness.world, owner)[0];
        let third = harness.team_avatar(harness.owner, 3);
        harness.clear_sent();

        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![third, first], current: third });
        harness.settle();

        assert!(harness.sent::<SceneEntityDisappearNotify>().is_empty());
        assert!(harness.sent::<SceneEntityAppearNotify>().is_empty());
        let updates = harness.sent::<SceneTeamUpdateNotify>();
        assert_eq!(updates.len(), 1);
        let current: Vec<bool> = updates[0]
            .1
            .scene_team_avatar_list
            .iter()
            .map(|avatar| avatar.is_player_cur_avatar)
            .collect();
        assert_eq!(current, [true, false]);
        assert!(harness.world.get::<CurrentAvatar>(third).is_some());
        assert_eq!(
            harness.world.get::<Visibility>(third),
            Some(&Visibility::Always)
        );
        assert_eq!(
            harness.world.get::<Visibility>(first),
            Some(&Visibility::Hidden)
        );
        assert_eq!(harness.events::<AvatarSwitched>().len(), 1);
    }

    const RESONANCE: u32 = 10301;

    /// Stands in for the seam's rebuild: every field avatar holds `RESONANCE`.
    fn resonate(world: &mut World) {
        let mut field = world.query_filtered::<&mut AvatarSceneInfo, With<OnField>>();
        for mut info in field.iter_mut(world) {
            info.0.team_resonance_list = vec![RESONANCE];
        }
    }

    fn hook_resonance(harness: &mut testing::Harness) {
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.team_changed.push(resonate);
    }

    /// Per update sent: its recipient and each listed avatar's resonance ids.
    fn resonance_lists(harness: &mut testing::Harness) -> Vec<(Recipient, Vec<Vec<u32>>)> {
        let listed = |entry: &SceneTeamAvatar| {
            let entity = entry.scene_entity_info.clone().and_then(|info| info.entity);
            let Some(scene_entity_info::Entity::Avatar(avatar)) = entity else {
                panic!("no avatar member");
            };

            avatar.team_resonance_list
        };

        harness
            .sent::<SceneTeamUpdateNotify>()
            .into_iter()
            .map(|(to, update)| {
                (
                    to,
                    update.scene_team_avatar_list.iter().map(listed).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn a_member_change_sends_one_update_carrying_the_rebuilt_resonances() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let first = on_field(&harness.world, owner)[0];
        let third = harness.team_avatar(harness.owner, 3);
        hook_resonance(&mut harness);
        harness.clear_sent();

        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![third, first], current: first });
        harness.settle();

        let everyone = Recipient::World { except: None };
        let expected = vec![(everyone, vec![vec![RESONANCE]; 2])];
        assert_eq!(resonance_lists(&mut harness), expected);
    }

    #[test]
    fn a_direct_team_sync_sends_its_one_update_in_place_with_the_resonances() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let first = on_field(&harness.world, owner)[0];
        let third = harness.team_avatar(harness.owner, 3);
        hook_resonance(&mut harness);
        harness.clear_sent();
        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![first, third], current: third });

        sync_player_team(&mut harness.world, owner);
        let everyone = Recipient::World { except: None };
        let expected = vec![(everyone, vec![vec![RESONANCE]; 2])];
        assert_eq!(resonance_lists(&mut harness), expected);

        harness.settle();
        assert!(harness.sent::<SceneTeamUpdateNotify>().is_empty());
    }

    #[test]
    fn a_guest_joining_sends_one_update_carrying_the_rebuilt_resonances() {
        let mut harness = testing::harness();
        four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        harness.add_player(Uid(20));
        hook_resonance(&mut harness);
        harness.clear_sent();

        harness.arrive_until_init(Uid(20));

        let everyone = Recipient::World { except: None };
        let expected = vec![(everyone, vec![vec![RESONANCE]; 4])];
        assert_eq!(resonance_lists(&mut harness), expected);
    }

    #[test]
    fn a_guest_leaving_sends_the_rest_one_update_carrying_the_rebuilt_resonances() {
        let mut harness = testing::harness();
        let (owner, team) = four_avatar_owner(&mut harness);
        set_mode(&mut harness.world, WorldMode::Multi);
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        hook_resonance(&mut harness);
        harness.clear_sent();

        crate::enter::leave_world(&mut harness.world, guest);
        harness.world.despawn(guest);
        harness.settle();

        assert_eq!(on_field(&harness.world, owner), [team[2], team[0]]);
        let others = Recipient::World { except: Some(Uid(20)) };
        let expected = vec![(others, vec![vec![RESONANCE]; 2])];
        assert_eq!(resonance_lists(&mut harness), expected);
    }
}
