use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{DelTeamEntityNotify, VisionType};
use open_shen_types::{EntityCategory, EntityId, Guid, SceneId, Uid};
use tracing::debug;

use crate::aoi::{GroupVisionTypes, LoadAnchor, Visibility, reset_view, set_anchor};
use crate::area::{CurrentArea, login_area};
use crate::authority::{self, AuthorityRule, refresh_authority};
use crate::config::WorldSceneConfig;
use crate::enter::EnterToken;
use crate::enter::transfer::dest::{Destination, OwnWorld, scene_kind};
use crate::enter::transfer::{Entering, LeavingWorld, Origin, SameScene, own_world};
use crate::entity::{
    PlayerOwned, SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, spawn_entities,
};
use crate::error::SceneError;
use crate::events::{EntryDropped, LeftScene};
use crate::ids::{EntityIdAlloc, EntityIndex, InScene};
use crate::info::InfoHooks;
use crate::kind::{SceneKind, SceneLifetime};
use crate::movement::location::{PlayerLocation, SavedPresence};
use crate::movement::place_player;
use crate::peer::release_peer;
use crate::scene::cutscene;
use crate::scene::{
    SceneRoot, despawn_scene, get_or_spawn_scene, is_retired, players_in_scene, scene_entity,
};
use crate::team::entities::{ensure_mp_level, spawn_team_entity, team_entity};
use crate::team::{
    CurrentAvatar, GunIds, OnField, Unentered, allowed_avatars_now, entry_field, field_in_mp,
    field_players, on_field, resize_fields, send_team_change, world_host,
};
use crate::weather::{enter_weather, leave_weather};
use crate::world::players::{scene_player_info, world_player_info};
use crate::world::{SceneLocation, owned_world_mut};

/// Marks the transfer holding this token as a console teleport.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleTeleport(pub EnterToken);

/// The player is a member of this scene: from `SceneInitFinishReq` until it leaves.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScenePresence {
    pub scene: Entity,
    pub scene_id: SceneId,
    pub kind: SceneKind,
}

/// A co-op player's field in the last non-dungeon scene it left: its world scene team share.
#[derive(Component, Clone, Debug)]
struct WorldShare(Vec<Entity>);

/// `SceneInitFinishReq`: membership, location, scene team and load anchor at the destination.
pub(crate) fn join_scene(world: &mut World, player: Entity) -> Result<Entity, SceneError> {
    let entering = *world
        .get::<Entering>(player)
        .ok_or(SceneError::NotInScene(player))?;
    let dest = entering.dest;
    let scene = get_or_spawn_scene(world, dest.scene_id)?;
    let unentered = world.entity_mut(player).take::<Unentered>();
    for hook in world.resource::<InfoHooks>().joining.clone() {
        hook(world, player, dest.scene_id);
    }
    // A joining hook may have dropped the level of a scene that starts over.
    ensure_mp_level(world, scene)?;

    let placed = match entering.origin.same_scene() {
        SameScene::No => spawn_scene_team(world, player, scene, &dest),
        SameScene::Yes => place_field_avatars(world, player, scene, &dest),
    };

    // A refused join is retried, so the guest stays out of the count until one succeeds.
    if let (Err(_), Some(unentered)) = (&placed, unentered) {
        world.entity_mut(player).insert(unentered);
    }

    placed?;
    resize_fields(world, scene);
    let before = world.get::<PlayerLocation>(player).copied();
    world.entity_mut(player).insert(ScenePresence {
        scene,
        scene_id: dest.scene_id,
        kind: dest.kind,
    });

    // The 7.2 client keeps its area over a same-scene jump and reports only a change.
    if entering.origin.same_scene() == SameScene::No {
        reset_area(world, player, &entering);
    }

    place_entering(world, player, scene, &entering);
    enter_weather(world, player);
    if own_world(world, player) == OwnWorld::Yes {
        save_presence(world, player, &entering, before);
    }

    set_anchor(world, player, scene, dest.pos);
    for hook in world.resource::<InfoHooks>().joined.clone() {
        hook(world, player);
    }

    follow_current(world, player);

    Ok(scene)
}

/// `place_player`, unless the keep switch holds a console tp's same-scene last valid spot.
pub(crate) fn place_entering(
    world: &mut World,
    player: Entity,
    scene: Entity,
    entering: &Entering,
) {
    let config = world.get_resource::<WorldSceneConfig>();
    let keep = config.is_some_and(|config| config.keep_last_valid_across_console_tp)
        && world
            .get::<ConsoleTeleport>(player)
            .is_some_and(|console| console.0 == entering.token);
    let before = world.get::<PlayerLocation>(player).copied();
    let dest = &entering.dest;
    place_player(world, player, scene, dest.pos, dest.rot);

    let Some(before) = before.filter(|before| keep && before.last_valid_scene == Some(scene))
    else {
        return;
    };
    if let Some(mut location) = world.get_mut::<PlayerLocation>(player) {
        location.last_valid_pos = before.last_valid_pos;
        location.last_valid_rot = before.last_valid_rot;
    }
}

/// Cleared on a scene change.
///
/// A login works it out from the spot, as relogs mostly go unreported.
fn reset_area(world: &mut World, player: Entity, entering: &Entering) {
    let held = world.entity_mut(player).take::<CurrentArea>();
    let Origin::Login(_) = entering.origin else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let dest = entering.dest;
    if let Some(area) = login_area(data.scene(), dest.scene_id, dest.pos, held) {
        world.entity_mut(player).insert(area);
    }
}

/// A joined hook may change `ActiveTeam`'s current, as the entry revive does for a dead one.
fn follow_current(world: &mut World, player: Entity) {
    let Some(current) = world.get::<ActiveTeam>(player).map(|team| team.current) else {
        return;
    };

    let field = on_field(world, player);
    if !field.contains(&current) {
        return;
    }

    for avatar in field {
        world.entity_mut(avatar).remove::<CurrentAvatar>();
    }

    world.entity_mut(current).insert(CurrentAvatar);
}

/// `prev_*` going from a big world into anything else.
///
/// A big-world entry clears the resume flag.
fn save_presence(
    world: &mut World,
    player: Entity,
    entering: &Entering,
    before: Option<PlayerLocation>,
) {
    let mut saved = world
        .get::<SavedPresence>(player)
        .copied()
        .unwrap_or_default();
    saved.cur_scene = Some(entering.dest.scene_id);
    // The previous scene is the last valid spot, not the raw one.
    if let Origin::InWorld { scene_id, .. } = entering.origin
        && entering.dest.kind != SceneKind::BigWorld
        && scene_kind(world, scene_id) == Ok(SceneKind::BigWorld)
    {
        let before = before.unwrap_or_default();
        saved.prev_scene = Some(scene_id);
        saved.prev_pos = before.last_valid_pos;
        saved.prev_rot = before.last_valid_rot;
    }

    if entering.dest.kind == SceneKind::BigWorld {
        saved.resume_at_prev = false;
    }

    world.entity_mut(player).insert(saved);
}

/// Team entity and field avatars, or neither: a refused join can be retried.
fn spawn_scene_team(
    world: &mut World,
    player: Entity,
    scene: Entity,
    dest: &Destination,
) -> Result<(), SceneError> {
    let team = spawn_team_entity(world, player, scene)?;
    let placed = place_field_avatars(world, player, scene, dest);
    if placed.is_err() {
        despawn_entities(world, &[team], field_vision());
    }

    placed
}

/// Fits the field to the team, hidden until `EnterSceneDoneReq`.
///
/// Avatars kept keep their ids.
fn place_field_avatars(
    world: &mut World,
    player: Entity,
    scene: Entity,
    dest: &Destination,
) -> Result<(), SceneError> {
    let Some(team) = world.get::<ActiveTeam>(player).cloned() else {
        debug!("{player} enters {} without a team", dest.scene_id);
        return Ok(());
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Ok(());
    };

    let current = if team.avatars.contains(&team.current) {
        team.current
    } else {
        team.avatars.first().copied().unwrap_or(team.current)
    };

    let held = on_field(world, player);
    let share = held_share(world, player, &held, dest.kind);
    let allowed = allowed_avatars_now(world, field_players(world), world_host(world, uid));
    let in_mp = field_in_mp(world, uid);
    let (desired, current) = entry_field(&share, &team.avatars, current, allowed, in_mp);
    let transform = Transform { pos: dest.pos, rot: dest.rot };

    let joining: Vec<Entity> = desired
        .iter()
        .copied()
        .filter(|avatar| !held.contains(avatar))
        .collect();
    spawn_joining(world, scene, uid, &joining, transform)?;

    let leaving: Vec<Entity> = held
        .iter()
        .copied()
        .filter(|avatar| !desired.contains(avatar))
        .collect();
    despawn_entities(world, &leaving, field_vision());
    for avatar in &leaving {
        take_off_field(world, *avatar, scene);
    }

    place_in_slots(world, &desired, current, transform);

    Ok(())
}

/// Spawns the avatars joining the field, hidden, each with a reserved weapon id.
fn spawn_joining(
    world: &mut World,
    scene: Entity,
    uid: Uid,
    joining: &[Entity],
    transform: Transform,
) -> Result<(), SceneError> {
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
    if let Err(error) = spawn_entities(world, specs, field_vision()) {
        if let Some(mut alloc) = world.get_mut::<EntityIdAlloc>(scene) {
            for weapon_id in &weapons {
                alloc.release(weapon_id.index());
            }
        }
        return Err(error);
    }

    for (avatar, weapon_id) in joining.iter().zip(weapons) {
        world
            .entity_mut(*avatar)
            .insert(OnField { slot: 0, weapon_id });
        reserve_gun_ids(world, scene, *avatar)?;
    }

    Ok(())
}

/// Puts each desired avatar in its slot at `transform`.
///
/// Only `current` stays the current avatar.
fn place_in_slots(world: &mut World, desired: &[Entity], current: Entity, transform: Transform) {
    for (slot, avatar) in desired.iter().enumerate() {
        let slot = u8::try_from(slot).expect("a team holds at most four avatars");
        let mut avatar = world.entity_mut(*avatar);
        avatar.insert(transform).remove::<CurrentAvatar>();
        if let Some(mut field) = avatar.get_mut::<OnField>() {
            field.slot = slot;
        }

        if avatar.id() == current {
            avatar.insert(CurrentAvatar);
        }
    }
}

/// The field here, else the world's share.
///
/// A dungeon's own scene team starts empty.
fn held_share(world: &World, player: Entity, held: &[Entity], dest: SceneKind) -> Vec<Entity> {
    if !held.is_empty() || dest == SceneKind::Dungeon {
        return held.to_vec();
    }

    world
        .get::<WorldShare>(player)
        .map(|share| share.0.clone())
        .unwrap_or_default()
}

/// Solo there is no share, so a later co-op entry fields the team.
fn keep_world_share(world: &mut World, player: Entity, uid: Uid, field: &[Entity]) {
    if field_in_mp(world, uid) {
        world.entity_mut(player).insert(WorldShare(field.to_vec()));
    } else {
        world.entity_mut(player).remove::<WorldShare>();
    }
}

/// The weapon's id comes with the avatar's.
pub(crate) fn reserve_weapon_ids(
    world: &mut World,
    scene: Entity,
    count: usize,
) -> Result<Vec<EntityId>, SceneError> {
    let mut alloc = world
        .get::<EntityIdAlloc>(scene)
        .cloned()
        .ok_or(SceneError::UnknownEntity(scene))?;
    let index = world.resource::<EntityIndex>();
    let ids = (0..count)
        .map(|_| alloc.allocate(EntityCategory::Weapon, scene, index))
        .collect::<Result<Vec<_>, _>>()?;
    world.entity_mut(scene).insert(alloc);

    Ok(ids)
}

/// An id for each gun the avatar's scene info lists, the one it has for a gun listed before.
pub(crate) fn reserve_gun_ids(
    world: &mut World,
    scene: Entity,
    avatar: Entity,
) -> Result<(), SceneError> {
    let info = world.get::<AvatarSceneInfo>(avatar);
    let guns = info.into_iter().flat_map(|info| &info.0.tps_weapon_list);
    let listed: BTreeSet<Guid> = guns.map(|gun| Guid(gun.guid)).collect();
    let mut held = world.get::<GunIds>(avatar).cloned().unwrap_or_default().0;
    let new: Vec<Guid> = listed
        .iter()
        .copied()
        .filter(|gun| !held.contains_key(gun))
        .collect();
    let ids = reserve_weapon_ids(world, scene, new.len())?;

    if let Some(mut alloc) = world.get_mut::<EntityIdAlloc>(scene) {
        for (_, id) in held.iter().filter(|(gun, _)| !listed.contains(gun)) {
            alloc.release(id.index());
        }
    }

    held.retain(|gun, _| listed.contains(gun));
    held.extend(new.into_iter().zip(ids));
    let mut avatar = world.entity_mut(avatar);
    if held.is_empty() {
        avatar.remove::<GunIds>();
    } else {
        avatar.insert(GunIds(held));
    }

    Ok(())
}

fn field_vision() -> VisionContext {
    VisionContext { kind: VisionType::MEET, param: 0 }
}

/// Removes the player's avatars, owned entities and team entity from the scene, then the player.
pub(crate) fn leave_scene(world: &mut World, player: Entity, vision: VisionContext) {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        return;
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let avatars = on_field(world, player);
    if presence.kind != SceneKind::Dungeon {
        keep_world_share(world, player, uid, &avatars);
    }

    let mut leaving = avatars.clone();
    leaving.extend(owned_in_scene(world, uid, presence.scene));

    reset_view(world, player);

    let members = players_in_scene(world, presence.scene);
    tell_team_entity_gone(world, uid, presence, &members);

    let mut remaining = members;
    remaining.retain(|other| *other != uid);

    despawn_entities(world, &leaving, vision);

    let hooks = world.resource::<InfoHooks>().player_leaving.clone();
    for hook in hooks {
        hook(world, player);
    }

    for avatar in avatars {
        take_off_field(world, avatar, presence.scene);
    }

    leave_weather(world, player);
    world
        .entity_mut(player)
        .remove::<(LoadAnchor, ScenePresence, GroupVisionTypes)>();
    cutscene::player_left(world, presence.scene, uid);
    authority::player_left(world, presence.scene, uid);
    if own_world(world, player) == OwnWorld::Yes {
        remember_location(world, player, presence.scene_id);
    }

    refresh_authority(world);
    if !remaining.is_empty() {
        let info = scene_player_info(world, presence.scene);
        send(world, Recipient::Players(remaining), info);
    }

    emit(world, LeftScene { uid, scene_id: presence.scene_id });
    despawn_if_unused(world, presence.scene);
}

/// The entities `uid` owns in the scene, in entity id order.
fn owned_in_scene(world: &mut World, uid: Uid, scene: Entity) -> Vec<Entity> {
    let mut owned = world.query::<(Entity, &PlayerOwned, &InScene)>();
    let mut owned: Vec<(u32, Entity)> = owned
        .iter(world)
        .filter(|(_, owner, in_scene)| owner.0 == uid && in_scene.scene == scene)
        .map(|(entity, _, in_scene)| (in_scene.id.raw(), entity))
        .collect();
    owned.sort_unstable();

    owned.into_iter().map(|(_, entity)| entity).collect()
}

/// Tells the whole scene, the leaver included, that the player's team entity is gone.
fn tell_team_entity_gone(world: &mut World, uid: Uid, presence: ScenePresence, members: &[Uid]) {
    let Some(team) = team_entity(world, uid, presence.scene) else {
        return;
    };
    let dropped = DelTeamEntityNotify {
        del_entity_id_list: world
            .get::<InScene>(team)
            .map(|at| at.id.raw())
            .into_iter()
            .collect(),
        scene_id: presence.scene_id.0,
        ..DelTeamEntityNotify::default()
    };
    send(world, Recipient::Players(members.to_vec()), dropped);
}

/// Gives up the player's unfinished entry into `scene_id`, once its `Entering` is gone.
pub(crate) fn drop_entry(world: &mut World, player: Entity, scene_id: SceneId) {
    if let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) {
        emit(world, EntryDropped { uid, scene_id });
    }
    if let Some(scene) = scene_entity(world, scene_id) {
        despawn_if_unused(world, scene);
    }
}

/// A `WhileOccupied` scene goes once nobody is in it or on the way in.
fn despawn_if_unused(world: &mut World, scene: Entity) {
    let Some(root) = world.get::<SceneRoot>(scene).copied() else {
        return;
    };

    if root.kind.lifetime() != SceneLifetime::WhileOccupied
        || !players_in_scene(world, scene).is_empty()
    {
        return;
    }

    // Nobody heads into a retired instance: an entry of its id goes to the fresh one.
    let retired = is_retired(world, scene);
    let mut entering = world.query::<&Entering>();
    let heading = entering
        .iter(world)
        .any(|entering| entering.dest.scene_id == root.id);
    if heading && !retired {
        return;
    }

    despawn_scene(world, scene);
}

/// Drops the field markers and frees the weapon id reserved with the avatar.
pub(crate) fn take_off_field(world: &mut World, avatar: Entity, scene: Entity) {
    let field = world.entity_mut(avatar).take::<OnField>();
    world.entity_mut(avatar).remove::<CurrentAvatar>();
    let Some(field) = field else {
        return;
    };

    let guns = world.entity_mut(avatar).take::<GunIds>();
    if let Some(mut alloc) = world.get_mut::<EntityIdAlloc>(scene) {
        alloc.release(field.weapon_id.index());
        for gun in guns.iter().flat_map(|guns| guns.0.values()) {
            alloc.release(gun.index());
        }
    }
}

fn remember_location(world: &mut World, player: Entity, scene_id: SceneId) {
    let Some(location) = world.get::<PlayerLocation>(player).copied() else {
        return;
    };

    let Some(mut owned) = owned_world_mut(world) else {
        return;
    };

    owned.scenes.entry(scene_id).or_default().owner_location = Some(SceneLocation {
        pos: location.pos,
        rot: location.rot,
        last_valid_pos: location.last_valid_pos,
        last_valid_rot: location.last_valid_rot,
    });
}

/// `PlayerPhase::Leaving`: logout, kick or transfer out of this world.
pub fn leave_world(world: &mut World, player: Entity) {
    let remove = VisionContext { kind: VisionType::REMOVE, param: 0 };
    leave_scene(world, player, remove);
    let heading = world
        .get::<Entering>(player)
        .map(|entering| entering.dest.scene_id);
    world
        .entity_mut(player)
        .remove::<(Entering, LeavingWorld, WorldShare)>();
    if let Some(scene_id) = heading {
        drop_entry(world, player, scene_id);
    }

    release_peer(world, player);
    let others = world.resource::<PlayerIndex>().len() > 1;
    if others {
        let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
        let info = world_player_info(world);
        send(world, Recipient::World { except: uid }, info);
        send_team_change(world, uid);
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_proto::game::SceneEntityDisappearNotify;
    use open_shen_types::{EntityCategory, Uid, Vec3};

    use super::*;
    use crate::aoi::{PlayerView, VisionTypeMutex};
    use crate::enter::{LoginEnter, LoginEnterKind, TransferDest, TransferReason};
    use crate::peer::peer_of;
    use crate::scene::scene_entity;
    use crate::team::current_avatar;
    use crate::team::entities::{TeamEntity, team_entity};
    use crate::testing;

    const GUEST: Uid = Uid(20);

    fn dungeon() -> TransferDest {
        TransferDest::Pos {
            scene_id: testing::DUNGEON,
            pos: Vec3::ZERO,
            rot: None,
        }
    }

    #[test]
    fn leaving_despawns_player_owned_entities_and_the_team_entity() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        let team = team_entity(&harness.world, harness.owner, scene).unwrap();
        let gadget = harness.spawn_in(scene, EntityCategory::Gadget, Vec3::ZERO);
        harness
            .world
            .entity_mut(gadget)
            .insert(PlayerOwned(harness.owner));
        let avatars = on_field(&harness.world, owner);

        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);

        assert!(harness.world.get_entity(team).is_err());
        assert!(harness.world.get_entity(gadget).is_err());
        for avatar in avatars {
            let in_scene = harness.world.get::<InScene>(avatar).unwrap();
            assert_ne!(in_scene.scene, scene);
        }

        let dungeon_scene = harness.world.get::<ScenePresence>(owner).unwrap().scene;
        assert!(team_entity(&harness.world, harness.owner, dungeon_scene).is_some());
    }

    #[test]
    fn a_new_scene_turns_forbidden_region_vision_back_on() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let region = harness.world.spawn_empty().id();
        crate::aoi::set_region_group_vision(&mut harness.world, owner, false);

        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);

        let types = [5].into_iter().collect();
        let mutex = VisionTypeMutex::new();
        crate::aoi::add_region_group_vision_types(&mut harness.world, owner, region, types, &mutex);
        assert!(crate::aoi::holds_group_vision_type(
            &harness.world,
            owner,
            5
        ));
    }

    #[test]
    fn the_leaving_player_misses_its_old_view_once() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let seen: Vec<u32> = {
            let view = harness.world.get::<PlayerView>(owner).unwrap();
            let mut ids: Vec<u32> = view.visible.values().map(|id| id.raw()).collect();
            ids.sort_unstable();
            ids
        };

        assert!(!seen.is_empty());
        crate::enter::begin_transfer(
            &mut harness.world,
            owner,
            dungeon(),
            TransferReason::DungeonEnter,
        )
        .unwrap();
        harness.clear_sent();

        let vision = harness.world.get::<Entering>(owner).unwrap().vision;
        leave_scene(&mut harness.world, owner, vision);

        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1, "{gone:?}");
        assert_eq!(gone[0].1.entity_list, seen);
        assert_eq!(gone[0].1.disappear_type, VisionType::MISS);
    }

    #[test]
    fn a_failed_join_leaves_nothing_behind_and_a_retry_joins_once() {
        use open_shen_proto::game::{EnterSceneReadyReq, SceneInitFinishReq};

        use crate::enter::handshake::handlers::{on_enter_scene_ready, on_scene_init_finish};

        let mut harness = testing::harness();
        harness.set_layout(SceneId(3), testing::layout());
        let team = harness.give_team(harness.owner);
        let owner = harness.player(harness.owner);
        harness.world.despawn(team[1]);
        let login = LoginEnter { kind: LoginEnterKind::Fresh };
        let token = crate::enter::begin_login_enter(&mut harness.world, owner, login).unwrap();
        let ctx = harness.ctx(harness.owner);
        let ready = EnterSceneReadyReq {
            enter_scene_token: token.0,
            ..EnterSceneReadyReq::default()
        };

        on_enter_scene_ready(&mut harness.world, &ctx, ready);
        let init = SceneInitFinishReq {
            enter_scene_token: token.0,
            ..SceneInitFinishReq::default()
        };

        let rsp = on_scene_init_finish(&mut harness.world, &ctx, init.clone());
        assert_ne!(rsp.retcode, 0);
        let scene = scene_entity(&harness.world, SceneId(3)).unwrap();
        assert!(harness.world.get::<ScenePresence>(owner).is_none());
        assert!(team_entity(&harness.world, harness.owner, scene).is_none());
        let alloc = harness.world.get::<EntityIdAlloc>(scene).unwrap();
        assert_eq!(alloc.reserved_len(), 0);

        harness
            .world
            .entity_mut(owner)
            .insert(ActiveTeam { avatars: vec![team[0]], current: team[0] });
        let rsp = on_scene_init_finish(&mut harness.world, &ctx, init);
        assert_eq!(rsp.retcode, 0);
        let mut teams = harness.world.query::<&TeamEntity>();
        assert_eq!(teams.iter(&harness.world).count(), 1);
        assert_eq!(on_field(&harness.world, owner), [team[0]]);
    }

    #[test]
    fn the_last_player_leaving_a_dungeon_despawns_it() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);
        let dungeon_scene = scene_entity(&harness.world, testing::DUNGEON).unwrap();
        let back = TransferDest::Pos { scene_id: SceneId(3), pos: Vec3::ZERO, rot: None };

        harness.transfer(owner, back, TransferReason::DungeonQuit);

        assert!(harness.world.get_entity(dungeon_scene).is_err());
        assert_eq!(scene_entity(&harness.world, testing::DUNGEON), None);
    }

    #[test]
    fn a_dungeon_stays_while_a_player_is_on_the_way_in() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);
        crate::enter::begin_transfer(
            &mut harness.world,
            guest,
            dungeon(),
            TransferReason::DungeonEnter,
        )
        .unwrap();
        let back = TransferDest::Pos { scene_id: SceneId(3), pos: Vec3::ZERO, rot: None };

        harness.transfer(owner, back, TransferReason::DungeonQuit);

        assert!(scene_entity(&harness.world, testing::DUNGEON).is_some());
        leave_world(&mut harness.world, guest);
        assert_eq!(scene_entity(&harness.world, testing::DUNGEON), None);
    }

    #[test]
    fn a_same_scene_entry_refits_the_field_to_the_player_count() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        assert_eq!(on_field(&harness.world, owner).len(), 2);
        for uid in [20, 21, 22] {
            harness.add_player(Uid(uid));
        }

        crate::enter::jump_in_place(&mut harness.world, owner).unwrap();
        harness.ready_and_init(harness.owner);

        let field = on_field(&harness.world, owner);
        assert_eq!(field.len(), 1);
        assert!(harness.world.get::<CurrentAvatar>(field[0]).is_some());
        harness.done_and_post(harness.owner);
    }

    /// A co-op guest of three avatars fielding `[first, third]`, not the team head's two.
    fn guest_on_a_share(harness: &mut testing::Harness) -> (Entity, [Entity; 3]) {
        harness.entered_owner();
        harness.add_player(GUEST);
        let guest = harness.arrive(GUEST);
        let third = harness.team_avatar(GUEST, 3);
        let mut team = harness.world.get::<ActiveTeam>(guest).unwrap().clone();
        team.avatars.push(third);
        team.current = third;
        let avatars = [team.avatars[0], team.avatars[1], third];
        harness.world.entity_mut(guest).insert(team);

        harness.ready_and_init(GUEST);
        harness.done_and_post(GUEST);
        harness.world.get_mut::<ActiveTeam>(guest).unwrap().current = avatars[0];
        harness.settle();
        assert_eq!(on_field(&harness.world, guest), [avatars[0], third]);

        (guest, avatars)
    }

    fn scene_3() -> TransferDest {
        TransferDest::Pos { scene_id: SceneId(3), pos: Vec3::ZERO, rot: None }
    }

    #[test]
    fn a_co_op_revive_in_the_same_scene_keeps_the_share() {
        let mut harness = testing::harness();
        let (guest, [first, _, third]) = guest_on_a_share(&mut harness);

        harness.transfer(guest, scene_3(), TransferReason::Revival);

        assert_eq!(on_field(&harness.world, guest), [first, third]);
    }

    #[test]
    fn a_co_op_move_to_another_world_scene_keeps_the_share() {
        let mut harness = testing::harness();
        let (guest, [first, _, third]) = guest_on_a_share(&mut harness);
        let room = TransferDest::Pos {
            scene_id: testing::ROOM,
            pos: Vec3::ZERO,
            rot: None,
        };

        harness.transfer(guest, room, TransferReason::TransPoint);

        assert_eq!(on_field(&harness.world, guest), [first, third]);
    }

    #[test]
    fn a_co_op_domain_fields_the_team_and_leaving_it_brings_the_share_back() {
        let mut harness = testing::harness();
        let (guest, [first, second, third]) = guest_on_a_share(&mut harness);

        harness.transfer(guest, dungeon(), TransferReason::DungeonEnter);
        assert_eq!(on_field(&harness.world, guest), [first, second]);
        harness.transfer(guest, scene_3(), TransferReason::DungeonQuit);

        assert_eq!(on_field(&harness.world, guest), [first, third]);
    }

    /// Player-core's part, the seam's joined hook: the team's lead follows an entry's lead.
    fn lead_follows_the_field(world: &mut World, player: Entity) {
        let field = on_field(world, player);
        let Some(lead) = current_avatar(world, player) else {
            return;
        };

        let mut team = world.get_mut::<ActiveTeam>(player).unwrap();
        if !field.contains(&team.current) {
            team.current = lead;
        }
    }

    #[test]
    fn a_co_op_entry_keeps_the_share_led_by_its_first_when_the_lead_is_outside_it() {
        let mut harness = testing::harness();
        let mut hooks = harness.world.resource_mut::<InfoHooks>();
        hooks.joined.push(lead_follows_the_field);
        let (guest, [first, second, third]) = guest_on_a_share(&mut harness);
        harness.transfer(guest, dungeon(), TransferReason::DungeonEnter);
        harness.world.get_mut::<ActiveTeam>(guest).unwrap().current = second;
        harness.settle();
        assert_eq!(current_avatar(&harness.world, guest), Some(second));

        harness.transfer(guest, scene_3(), TransferReason::DungeonQuit);

        assert_eq!(on_field(&harness.world, guest), [first, third]);
        assert_eq!(current_avatar(&harness.world, guest), Some(first));
    }

    #[test]
    fn a_co_op_domain_on_the_candidate_lock_brings_the_share_back_after_a_switch_inside() {
        let mut harness = testing::harness();
        let (guest, [first, second, third]) = guest_on_a_share(&mut harness);
        let shared = harness.world.get::<ActiveTeam>(guest).unwrap().clone();
        let picks = ActiveTeam { avatars: vec![third, second], current: third };
        crate::enter::begin_transfer(
            &mut harness.world,
            guest,
            dungeon(),
            TransferReason::DungeonEnter,
        )
        .unwrap();
        harness.world.entity_mut(guest).insert(picks);
        harness.ready_and_init(GUEST);
        harness.done_and_post(GUEST);
        assert_eq!(on_field(&harness.world, guest), [third, second]);
        harness.world.get_mut::<ActiveTeam>(guest).unwrap().current = second;
        harness.settle();

        crate::enter::begin_transfer(
            &mut harness.world,
            guest,
            scene_3(),
            TransferReason::DungeonQuit,
        )
        .unwrap();
        harness.world.entity_mut(guest).insert(shared);
        harness.ready_and_init(GUEST);
        harness.done_and_post(GUEST);

        assert_eq!(on_field(&harness.world, guest), [first, third]);
        assert_eq!(current_avatar(&harness.world, guest), Some(first));
    }

    #[test]
    fn a_kept_share_is_cut_to_its_lead_once_a_third_player_has_joined() {
        let mut harness = testing::harness();
        let (guest, [first, _, third]) = guest_on_a_share(&mut harness);
        harness.world.get_mut::<ActiveTeam>(guest).unwrap().current = third;
        harness.settle();
        assert_eq!(on_field(&harness.world, guest), [first, third]);
        harness.transfer(guest, dungeon(), TransferReason::DungeonEnter);
        harness.add_player(Uid(21));
        harness.arrive_until_init(Uid(21));
        harness.done_and_post(Uid(21));

        harness.transfer(guest, scene_3(), TransferReason::DungeonQuit);

        assert_eq!(on_field(&harness.world, guest), [third]);
    }

    #[test]
    fn leaving_the_world_drops_the_share() {
        let mut harness = testing::harness();
        let (guest, _) = guest_on_a_share(&mut harness);
        harness.transfer(guest, dungeon(), TransferReason::DungeonEnter);
        assert!(harness.world.get::<WorldShare>(guest).is_some());

        leave_world(&mut harness.world, guest);

        assert!(harness.world.get::<WorldShare>(guest).is_none());
    }

    #[test]
    fn a_team_change_late_in_an_entry_lands_once_the_entry_ends() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let team = harness.world.get::<ActiveTeam>(owner).unwrap().clone();
        let here = TransferDest::Pos { scene_id: SceneId(3), pos: Vec3::ZERO, rot: None };
        crate::enter::begin_transfer(&mut harness.world, owner, here, TransferReason::TransPoint)
            .unwrap();
        harness.ready_and_init(harness.owner);
        harness.world.entity_mut(owner).insert(ActiveTeam {
            avatars: vec![team.avatars[1]],
            current: team.avatars[1],
        });

        harness.settle();
        assert_eq!(on_field(&harness.world, owner).len(), 2);

        harness.done_and_post(harness.owner);

        assert_eq!(on_field(&harness.world, owner), [team.avatars[1]]);
    }

    #[test]
    fn leaving_tells_the_others_to_drop_the_team_entity() {
        use open_shen_proto::game::{DelTeamEntityNotify, SyncTeamEntityNotify};

        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        let scene = harness.world.get::<ScenePresence>(guest).unwrap().scene;
        let team = team_entity(&harness.world, Uid(20), scene).unwrap();
        let team_id = harness.world.get::<InScene>(team).unwrap().id.raw();
        harness.clear_sent();

        leave_world(&mut harness.world, guest);

        let dropped = harness.sent::<DelTeamEntityNotify>();
        assert_eq!(dropped.len(), 1);
        assert_eq!(
            dropped[0].0,
            Recipient::Players(vec![harness.owner, Uid(20)])
        );
        assert_eq!(dropped[0].1.del_entity_id_list, [team_id]);
        assert_eq!(dropped[0].1.scene_id, 3);
        assert!(harness.sent::<SyncTeamEntityNotify>().is_empty());
    }

    #[test]
    fn leaving_the_world_tells_the_others_the_team_without_the_leaver() {
        use open_shen_proto::MessageKind;

        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        harness.clear_sent();

        leave_world(&mut harness.world, guest);

        let sent = harness.world.resource_mut::<Outbox>().take();
        let watched = [
            MessageKind::WorldPlayerInfoNotify,
            MessageKind::SceneTeamUpdateNotify,
        ];
        let order: Vec<MessageKind> = sent
            .iter()
            .map(|outbound| outbound.packet.kind())
            .filter(|kind| watched.contains(kind))
            .collect();
        assert_eq!(order, watched);
        let update = sent.into_iter().find_map(|outbound| match outbound.packet {
            Packet::SceneTeamUpdateNotify(update) => Some((outbound.to, update)),
            _ => None,
        });

        let (to, update) = update.unwrap();
        assert_eq!(to, Recipient::World { except: Some(Uid(20)) });
        let owners: Vec<u32> = update
            .scene_team_avatar_list
            .iter()
            .map(|avatar| avatar.player_uid)
            .collect();
        assert!(!owners.is_empty());
        assert!(owners.iter().all(|uid| *uid == harness.owner.0));
        assert!(!update.is_in_mp);
    }

    #[test]
    fn a_player_alone_is_told_to_drop_its_own_team_entity() {
        use open_shen_proto::game::DelTeamEntityNotify;

        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        harness.clear_sent();

        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);

        let dropped = harness.sent::<DelTeamEntityNotify>();
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].0, Recipient::Players(vec![harness.owner]));
        assert_eq!(dropped[0].1.scene_id, 3);
    }

    #[test]
    fn leaving_the_world_releases_the_peer() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));

        leave_world(&mut harness.world, guest);

        assert_eq!(peer_of(&harness.world, Uid(20)), None);
        assert!(harness.world.get::<ScenePresence>(guest).is_none());
        assert!(on_field(&harness.world, guest).is_empty());
    }

    #[test]
    fn leaving_writes_the_owner_location() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let pos = Vec3::new(30.0, 1.0, 40.0);
        let valid = Vec3::new(20.0, 1.0, 10.0);
        let valid_rot = Vec3::new(0.0, 90.0, 0.0);
        let mut location = harness.world.get_mut::<PlayerLocation>(owner).unwrap();
        location.pos = pos;
        location.last_valid_pos = valid;
        location.last_valid_rot = valid_rot;

        harness.transfer(owner, dungeon(), TransferReason::DungeonEnter);

        let owned = crate::world::owned_world(&harness.world).unwrap();
        let location = owned.scenes[&SceneId(3)].owner_location.unwrap();
        assert_eq!(location.pos, pos);
        let saved = harness.world.get::<SavedPresence>(owner).unwrap();
        assert_eq!(saved.cur_scene, Some(testing::DUNGEON));
        assert_eq!(saved.prev_scene, Some(SceneId(3)));
        assert_eq!(saved.prev_pos, valid);
        assert_eq!(saved.prev_rot, valid_rot);
    }

    #[test]
    fn a_guests_moves_in_another_players_world_never_touch_its_saved_login_location() {
        let mut harness = testing::harness();
        harness.entered_owner();
        let guest = harness.add_player(Uid(20));
        let before_visit = SavedPresence {
            cur_scene: Some(SceneId(3)),
            prev_scene: Some(SceneId(3)),
            prev_pos: Vec3::new(1.0, 2.0, 3.0),
            prev_rot: Vec3::new(0.0, 45.0, 0.0),
            resume_at_prev: true,
        };

        harness.world.entity_mut(guest).insert(before_visit);

        harness.arrive_until_init(Uid(20));
        harness.done_and_post(Uid(20));
        harness.transfer(guest, dungeon(), TransferReason::DungeonEnter);
        leave_world(&mut harness.world, guest);

        let saved = harness.world.get::<SavedPresence>(guest).copied();
        let owned = crate::world::owned_world(&harness.world).unwrap();
        assert_eq!(saved, Some(before_visit));
        assert!(
            owned
                .scenes
                .values()
                .all(|scene| scene.owner_location.is_none())
        );
    }

    #[test]
    fn the_joined_hooks_see_the_placed_field_avatars() {
        #[derive(Resource, Default)]
        struct Seen(Vec<usize>);

        fn record(world: &mut World, player: Entity) {
            let fielded = on_field(world, player).len();
            world.resource_mut::<Seen>().0.push(fielded);
        }

        let mut harness = testing::harness();
        harness.world.init_resource::<Seen>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .joined
            .push(record);

        harness.entered_owner();

        assert_eq!(harness.world.resource::<Seen>().0, [2]);
    }

    #[test]
    fn a_joined_hook_that_changes_the_current_avatar_fields_it_before_the_burst() {
        use open_shen_proto::game::PlayerEnterSceneInfoNotify;

        fn second_leads(world: &mut World, player: Entity) {
            let mut team = world.get_mut::<ActiveTeam>(player).unwrap();
            team.current = team.avatars[1];
        }

        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .joined
            .push(second_leads);

        let owner = harness.initialized_owner();

        let field = on_field(&harness.world, owner);
        assert!(harness.world.get::<CurrentAvatar>(field[0]).is_none());
        assert!(harness.world.get::<CurrentAvatar>(field[1]).is_some());
        let info = harness.sent::<PlayerEnterSceneInfoNotify>();
        let second_id = harness.world.get::<InScene>(field[1]).unwrap().id.raw();
        assert_eq!(info[0].1.cur_avatar_entity_id, second_id);
    }

    #[test]
    fn a_joining_hook_picks_the_field_before_it_is_placed() {
        #[derive(Resource, Default)]
        struct Seen(Vec<(usize, SceneId)>);

        fn second_alone(world: &mut World, player: Entity, scene_id: SceneId) {
            let fielded = on_field(world, player).len();
            world.resource_mut::<Seen>().0.push((fielded, scene_id));
            let mut team = world.get_mut::<ActiveTeam>(player).unwrap();
            team.avatars.remove(0);
            team.current = team.avatars[0];
        }

        let mut harness = testing::harness();
        harness.world.init_resource::<Seen>();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .joining
            .push(second_alone);

        let owner = harness.initialized_owner();

        let field = on_field(&harness.world, owner);
        let team = harness.world.get::<ActiveTeam>(owner).unwrap();
        assert_eq!(field, team.avatars);
        assert_eq!(field.len(), 1);
        assert!(harness.world.get::<CurrentAvatar>(field[0]).is_some());
        let scene_id = harness.world.get::<ScenePresence>(owner).unwrap().scene_id;
        assert_eq!(harness.world.resource::<Seen>().0, [(0, scene_id)]);
    }
}
