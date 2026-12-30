use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{EntityMoveRoomNotify, VisionType};
use open_shen_types::{EntityId, PeerId, Uid, Vec3};
use tracing::{debug, trace, warn};

use crate::aoi::anchor::set_anchor;
use crate::aoi::batch::{push_appear, push_disappear};
use crate::aoi::eye::{clear_eye_point, drop_eye_point, eye_point};
use crate::aoi::sight::{Eye, SceneSight, SpawnRoom};
use crate::aoi::view::{PlayerView, ViewDiff, ViewState, Viewer, can_see, diff_views};
use crate::aoi::vision::group::{GroupVisionType, GroupVisionTypes, clear_group_vision_types};
use crate::aoi::vision::{ActiveParentQuests, Visibility};
use crate::authority::{Authority, claim_authority, claim_on_entering, owner_comes_into_view};
use crate::enter::ScenePresence;
use crate::entity::{Transform, VisionContext};
use crate::ids::{InScene, entity_by_id};
use crate::invoke::{InvokeCtx, controls};
use crate::peer::Peer;

#[derive(Resource, Debug, Default)]
pub struct AoiStats {
    pub recomputes: u64,
    pub relocations: u64,
    pub appears: u64,
    pub disappears: u64,
    pub slow_ticks: u64,
}

const SLOW_TICK: Duration = Duration::from_millis(5);

const MEET: VisionContext = VisionContext { kind: VisionType::MEET, param: 0 };

const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

/// Active viewers of `entity`, in peer order.
pub fn viewers_of(world: &World, entity: Entity) -> Vec<Uid> {
    let Some(mut views) = world.try_query::<(&PlayerUid, &PlayerView, Option<&Peer>)>() else {
        return Vec::new();
    };

    let mut viewers: Vec<(Option<PeerId>, Uid)> = views
        .iter(world)
        .filter(|(_, view, _)| view.state == ViewState::Active)
        .filter(|(_, view, _)| view.visible.contains_key(&entity))
        .map(|(uid, _, peer)| (peer.map(|peer| peer.0), uid.0))
        .collect();
    viewers.sort_by_key(|(peer, uid)| (peer.is_none(), *peer, *uid));

    viewers.into_iter().map(|(_, uid)| uid).collect()
}

/// Players with an active view of `scene`, in peer order.
fn active_views(world: &World, scene: Option<Entity>) -> Vec<(Entity, Uid)> {
    let Some(mut views) = world.try_query::<(Entity, &PlayerUid, &PlayerView, Option<&Peer>)>()
    else {
        return Vec::new();
    };

    let mut active: Vec<(Option<PeerId>, Uid, Entity)> = views
        .iter(world)
        .filter(|(_, _, view, _)| view.state == ViewState::Active)
        .filter(|(_, _, view, _)| scene.is_none() || view.scene == scene)
        .map(|(player, uid, _, peer)| (peer.map(|peer| peer.0), uid.0, player))
        .collect();
    active.sort_by_key(|(peer, uid, _)| (peer.is_none(), *peer, *uid));

    active
        .into_iter()
        .map(|(_, uid, player)| (player, uid))
        .collect()
}

/// The eye of the player's eye point, else its current avatar, while that is in `scene`.
fn eye_of(world: &World, player: Entity, scene: Entity) -> Option<(Eye, Vec3)> {
    let avatar = match eye_point(world, player) {
        Some(held) => held.entity,
        None => crate::team::current_avatar(world, player)?,
    };

    if world.get::<InScene>(avatar)?.scene != scene {
        return None;
    }

    let pos = world.get::<Transform>(avatar)?.pos;
    let sight = world.get::<SceneSight>(scene)?;

    Some((sight.eye(avatar, pos), pos))
}

fn viewer<'a>(world: &'a World, player: Entity, uid: Uid, eye: Option<Eye>) -> Viewer<'a> {
    static NO_QUESTS: ActiveParentQuests = ActiveParentQuests(std::collections::BTreeSet::new());
    Viewer {
        uid,
        eye,
        quests: world
            .get::<ActiveParentQuests>(player)
            .unwrap_or(&NO_QUESTS),
        vision_types: world.get::<GroupVisionTypes>(player),
    }
}

/// Everything the player sees now, from its view's scene and its current eye.
pub(crate) fn recompute_view(world: &World, player: Entity) -> Vec<(Entity, EntityId)> {
    let Some(scene) = world.get::<PlayerView>(player).and_then(|view| view.scene) else {
        return Vec::new();
    };

    let (Some(sight), Some(uid)) = (
        world.get::<SceneSight>(scene),
        world.get::<PlayerUid>(player),
    ) else {
        return Vec::new();
    };

    let eye = eye_of(world, player, scene).map(|(eye, _)| eye);
    let viewer = viewer(world, player, uid.0, eye);

    sight
        .candidates(eye.as_ref())
        .into_iter()
        .filter(|entity| can_see(&viewer, sight, *entity))
        .filter_map(|entity| Some((entity, sight.placement(entity)?.id)))
        .collect()
}

/// Pushes the disappear notify, then the appear notify, and records them in the view.
fn apply_diff(
    world: &mut World,
    player: Entity,
    uid: Uid,
    diff: ViewDiff,
    appear: VisionContext,
    disappear: VisionContext,
) {
    let Some(scene) = world.get::<PlayerView>(player).and_then(|view| view.scene) else {
        return;
    };

    let ids: Vec<(Entity, EntityId)> = {
        let sight = world.get::<SceneSight>(scene);
        diff.appear
            .iter()
            .filter_map(|entity| Some((*entity, sight?.placement(*entity)?.id)))
            .collect()
    };

    if let Some(mut view) = world.get_mut::<PlayerView>(player) {
        for (entity, _) in &diff.disappear {
            view.visible.remove(entity);
        }
        view.visible.extend(ids.iter().copied());
    }

    push_disappear(world, uid, &diff.disappear, disappear);
    let appearing: Vec<Entity> = ids.into_iter().map(|(entity, _)| entity).collect();
    claim_on_entering(world, &appearing);
    owner_comes_into_view(world, uid, &appearing);
    push_appear(world, uid, &appearing, appear);
}

/// Takes the eye anew and sends the whole view's difference, as an eye point change needs.
pub(crate) fn refresh_view(world: &mut World, player: Entity, uid: Uid) {
    let Some(scene) = world.get::<PlayerView>(player).and_then(|view| view.scene) else {
        return;
    };

    let eye = eye_of(world, player, scene).map(|(eye, _)| eye);
    if let Some(mut view) = world.get_mut::<PlayerView>(player) {
        view.eye = eye;
    }

    sync_view(world, player, uid);
}

/// No current avatar in the scene ends the eye point.
fn check_eye_point(world: &mut World, player: Entity, scene: Entity) {
    let Some(region) = eye_point(world, player).map(|held| held.spec.region.entity) else {
        return;
    };

    let placed = crate::team::current_avatar(world, player)
        .and_then(|avatar| world.get::<InScene>(avatar))
        .is_some_and(|in_scene| in_scene.scene == scene);
    if !placed {
        debug!("{player} lost its current avatar, its eye point goes");
        clear_eye_point(world, player, region);
    }
}

/// Recomputes the player's whole view and sends the difference.
fn sync_view(world: &mut World, player: Entity, uid: Uid) {
    world.resource_mut::<AoiStats>().recomputes += 1;
    let new = recompute_view(world, player);
    let diff = match world.get::<PlayerView>(player) {
        Some(view) => diff_views(&view.visible, &new),
        None => return,
    };
    apply_diff(world, player, uid, diff, MEET, MISS);
}

/// Each active viewer of `scene` gains or loses `entities` and sight groups, `except` unnotified.
pub(crate) fn refresh_entities(
    world: &mut World,
    scene: Entity,
    entities: &[Entity],
    gained: VisionContext,
    lost: VisionContext,
    except: Option<Uid>,
) {
    let mut entities = entities.to_vec();
    if let Some(sight) = world.get::<SceneSight>(scene) {
        let owners = entities.len();
        for at in 0..owners {
            entities.extend(sight.followers_of(entities[at]).iter().copied());
        }
    }

    let views = active_views(world, Some(scene));
    claim_before_appear(world, scene, &views, &entities);
    for (player, uid) in views {
        let diff = entity_diff(world, player, uid, scene, &entities);
        if except == Some(uid) {
            apply_diff(world, player, uid, diff, silent(gained), silent(lost));
        } else {
            apply_diff(world, player, uid, diff, gained, lost);
        }
    }
}

/// Each unheld entity about to enter a view takes its authority before any appear is built.
fn claim_before_appear(
    world: &mut World,
    scene: Entity,
    views: &[(Entity, Uid)],
    entities: &[Entity],
) {
    let mut claims = Vec::new();
    for entity in entities {
        if world.get::<Authority>(*entity).is_some() {
            continue;
        }

        let mut entering = Vec::new();
        for (player, uid) in views {
            if !entity_diff(world, *player, *uid, scene, &[*entity])
                .appear
                .is_empty()
            {
                entering.push(*uid);
            }
        }

        if !entering.is_empty() {
            claims.push((*entity, entering));
        }
    }

    claim_authority(world, &claims);
}

const fn silent(vision: VisionContext) -> VisionContext {
    VisionContext { kind: VisionType::REPLACE_NO_NOTIFY, ..vision }
}

fn entity_diff(
    world: &World,
    player: Entity,
    uid: Uid,
    scene: Entity,
    entities: &[Entity],
) -> ViewDiff {
    let mut diff = ViewDiff::default();
    let (Some(view), Some(sight)) = (
        world.get::<PlayerView>(player),
        world.get::<SceneSight>(scene),
    ) else {
        return diff;
    };

    let viewer = viewer(world, player, uid, view.eye);
    let mut seen = HashSet::with_capacity(entities.len());
    for entity in entities {
        if !seen.insert(*entity) {
            continue;
        }

        let sees = can_see(&viewer, sight, *entity);
        match (view.visible.get(entity), sees) {
            (None, true) => diff.appear.push(*entity),
            (Some(id), false) => diff.disappear.push((*entity, *id)),
            _ => {}
        }
    }

    diff
}

/// Marks the view active, shows `first` (the own avatar) to every active viewer, then the rest.
pub fn activate_view(world: &mut World, player: Entity, first: Option<(Entity, VisionContext)>) {
    let Some(presence) = world.get::<ScenePresence>(player).copied() else {
        debug!("view of {player} activated outside any scene");
        return;
    };

    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let mut view = world
        .entity_mut(player)
        .take::<PlayerView>()
        .unwrap_or_default();
    if view.scene != Some(presence.scene) {
        view.visible.clear();
    }

    view.scene = Some(presence.scene);
    view.state = ViewState::Active;
    view.eye = eye_of(world, player, presence.scene).map(|(eye, _)| eye);
    world.entity_mut(player).insert(view);
    if let Some((avatar, vision)) = first {
        set_visibility(world, avatar, Visibility::Always, vision);
    }

    sync_view(world, player, uid);
}

/// Misses the whole view.
///
/// The 7.2 client keeps old entities on a goto otherwise.
pub fn reset_view(world: &mut World, player: Entity) {
    drop_eye_point(world, player);
    clear_group_vision_types(world, player);
    let Some(mut view) = world.get_mut::<PlayerView>(player) else {
        return;
    };

    let mut gone: Vec<(Entity, EntityId)> =
        std::mem::take(&mut *view).visible.into_iter().collect();
    gone.sort_by_key(|(_, id)| id.raw());
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    push_disappear(world, uid, &gone, MISS);
}

/// Re-places an entity under a new visibility and tells each active viewer what changed.
pub fn set_visibility(
    world: &mut World,
    entity: Entity,
    visibility: Visibility,
    vision: VisionContext,
) {
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return;
    };

    let pos = world
        .get::<Transform>(entity)
        .map(|transform| transform.pos)
        .unwrap_or_default();
    world.entity_mut(entity).insert(visibility);
    if let Some(mut sight) = world.get_mut::<SceneSight>(in_scene.scene) {
        sight.place(entity, in_scene.id, visibility, pos);
    }

    refresh_entities(world, in_scene.scene, &[entity], vision, vision, None);
}

/// Takes an entity one player sees away and shows it anew, so its client builds it where we hold it.
pub(crate) fn show_again(world: &mut World, player: Entity, entity: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let Some(id) = world
        .get::<PlayerView>(player)
        .and_then(|view| view.visible.get(&entity).copied())
    else {
        return;
    };

    let diff = ViewDiff {
        appear: vec![entity],
        disappear: vec![(entity, id)],
    };
    apply_diff(world, player, uid, diff, MEET, MISS);
}

/// Places freshly spawned entities and shows them to whoever sees them.
pub(crate) fn place_spawned(
    world: &mut World,
    spawned: &[Entity],
    vision: VisionContext,
    except: Option<Uid>,
) {
    let mut by_scene: Vec<(Entity, Vec<Entity>)> = Vec::new();
    for entity in spawned {
        let (Some(in_scene), Some(visibility)) = (
            world.get::<InScene>(*entity).copied(),
            world.get::<Visibility>(*entity).copied(),
        ) else {
            continue;
        };

        let pos = world
            .get::<Transform>(*entity)
            .map(|transform| transform.pos)
            .unwrap_or_default();
        let vision_type = world.get::<GroupVisionType>(*entity).map(|tagged| tagged.0);
        let room = world.entity_mut(*entity).take::<SpawnRoom>();
        if let Some(mut sight) = world.get_mut::<SceneSight>(in_scene.scene) {
            if let Some(SpawnRoom(room)) = room {
                sight.move_room(*entity, room);
            }

            sight.place(*entity, in_scene.id, visibility, pos);
            if let Some(vision_type) = vision_type {
                sight.set_group_vision_type(*entity, vision_type);
            }
        }

        match by_scene
            .iter_mut()
            .find(|(scene, _)| *scene == in_scene.scene)
        {
            Some((_, listed)) => listed.push(*entity),
            None => by_scene.push((in_scene.scene, vec![*entity])),
        }
    }

    for (scene, entities) in by_scene {
        refresh_entities(world, scene, &entities, vision, vision, except);
    }
}

/// Removes entities from sight and sends their disappear to the views still holding them.
pub(crate) fn remove_despawned(
    world: &mut World,
    leaving: &[(Entity, InScene)],
    vision: VisionContext,
    except: Option<Uid>,
) {
    let mut by_scene: Vec<(Entity, Vec<Entity>)> = Vec::new();
    for (entity, in_scene) in leaving {
        if let Some(mut sight) = world.get_mut::<SceneSight>(in_scene.scene) {
            sight.remove(*entity);
        }
        match by_scene
            .iter_mut()
            .find(|(scene, _)| *scene == in_scene.scene)
        {
            Some((_, listed)) => listed.push(*entity),
            None => by_scene.push((in_scene.scene, vec![*entity])),
        }
    }

    for (scene, entities) in by_scene {
        refresh_entities(world, scene, &entities, vision, vision, except);
    }
}

type MovedQuery = (Entity, &'static InScene, &'static Transform);

/// Moves each changed entity in its scene's sight.
///
/// The entities whose sight moved, by scene.
fn relocate_moved(
    world: &mut World,
    moved: &mut QueryState<MovedQuery, Changed<Transform>>,
) -> HashMap<Entity, Vec<Entity>> {
    let mut changed: Vec<(Entity, InScene, Vec3)> = moved
        .iter(world)
        .map(|(entity, in_scene, transform)| (entity, *in_scene, transform.pos))
        .collect();
    // Query order follows the archetype layout, which any new component reshuffles.
    changed.sort_unstable_by_key(|(entity, in_scene, _)| (in_scene.id.raw(), *entity));

    let mut relocated: HashMap<Entity, Vec<Entity>> = HashMap::new();
    for (entity, in_scene, pos) in changed {
        let Some(mut sight) = world.get_mut::<SceneSight>(in_scene.scene) else {
            continue;
        };

        if sight.relocate(entity, pos).is_none() {
            continue;
        }

        let followers = sight.followers_of(entity).to_vec();
        let listed = relocated.entry(in_scene.scene).or_default();
        listed.push(entity);
        listed.extend(followers);
        world.resource_mut::<AoiStats>().relocations += 1;
    }

    relocated
}

/// Updates each player's eye and what it sees, once per tick.
///
/// Runs in `Phase::World`, before `refresh_authority`.
pub fn update_sight(
    world: &mut World,
    moved: &mut QueryState<MovedQuery, Changed<Transform>>,
    quests: &mut QueryState<Entity, Changed<ActiveParentQuests>>,
) {
    let started = Instant::now();
    let relocated = relocate_moved(world, moved);

    let refilter: HashSet<Entity> = quests.iter(world).collect();
    for (player, uid) in active_views(world, None) {
        let Some(view) = world.get::<PlayerView>(player) else {
            continue;
        };

        let Some(scene) = view.scene else {
            continue;
        };

        check_eye_point(world, player, scene);
        let Some(held_eye) = world.get::<PlayerView>(player).map(|view| view.eye) else {
            continue;
        };

        let eye = eye_of(world, player, scene);
        let new_eye = eye.map(|(eye, _)| eye);
        if let Some(mut view) = world.get_mut::<PlayerView>(player) {
            view.eye = new_eye;
        }

        if held_eye != new_eye || refilter.contains(&player) {
            sync_view(world, player, uid);
        } else if let Some(moved) = relocated.get(&scene) {
            let diff = entity_diff(world, player, uid, scene, moved);
            apply_diff(world, player, uid, diff, MEET, MISS);
        }

        if let Some((_, pos)) = eye {
            set_anchor(world, player, scene, pos);
        }
    }

    let elapsed = started.elapsed();
    if elapsed > SLOW_TICK {
        world.resource_mut::<AoiStats>().slow_ticks += 1;
        static SLOW: AtomicU32 = AtomicU32::new(0);
        let count = SLOW.fetch_add(1, Ordering::Relaxed) + 1;
        if count == 1 || count.is_power_of_two() {
            warn!("update_sight took {elapsed:?} ({count} slow ticks so far)");
        }
    }
}

/// Shows and hides the groups of each player's changed vision types.
///
/// Runs after the regions: their triggers' packets reach only players who see the group.
pub fn refilter_vision_types(
    world: &mut World,
    changed: &mut QueryState<Entity, Changed<GroupVisionTypes>>,
) {
    let changed: HashSet<Entity> = changed.iter(world).collect();
    if changed.is_empty() {
        return;
    }

    for (player, uid) in active_views(world, None) {
        if changed.contains(&player) {
            sync_view(world, player, uid);
        }
    }
}

/// Moves an entity to another room on its controller's request, in room scenes only.
///
/// The sender must control the entity, as for a move. Room 0 is ignored.
pub(crate) fn on_entity_move_room(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: EntityMoveRoomNotify,
) {
    if notify.dest_room_id == 0 {
        return;
    }

    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        return;
    };

    let Some(Peer(peer)) = world.get::<Peer>(ctx.player).copied() else {
        return;
    };

    let invoke = InvokeCtx {
        uid: ctx.uid,
        player: ctx.player,
        scene: presence.scene,
        peer,
    };

    let Some(entity) = entity_by_id(world, presence.scene, EntityId::from_raw(notify.entity_id))
    else {
        trace!(
            "room move for unknown entity {:#x} from {}",
            notify.entity_id, ctx.uid
        );
        return;
    };

    if !controls(world, &invoke, entity) {
        debug!(
            "{} moved {entity} to a room without controlling it",
            ctx.uid
        );
        return;
    }

    move_room(world, entity, notify.dest_room_id);
}

/// 0 outside a room scene or off every scene.
pub fn room_of(world: &World, entity: Entity) -> u32 {
    world
        .get::<InScene>(entity)
        .and_then(|in_scene| world.get::<SceneSight>(in_scene.scene))
        .map_or(0, |sight| sight.room(entity))
}

/// Room scenes only: lists `entity` in `room` and shows or hides it to each viewer.
pub fn move_room(world: &mut World, entity: Entity, room: u32) {
    let Some(scene) = world.get::<InScene>(entity).map(|in_scene| in_scene.scene) else {
        return;
    };

    let Some(mut sight) = world.get_mut::<SceneSight>(scene) else {
        return;
    };

    let Some(_) = sight.move_room(entity, room) else {
        return;
    };

    refresh_entities(world, scene, &[entity], MEET, MISS, None);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use open_shen_proto::game::{
        MotionState, SceneEntityAppearNotify, SceneEntityDisappearNotify, SceneEntityMoveNotify,
    };
    use open_shen_types::{ClientSeq, EntityCategory, QuestId, SceneId};

    use super::*;
    use crate::aoi::batch::ViewHooks;
    use crate::aoi::vision::VisionLevel;
    use crate::aoi::vision::group::{
        GroupVisionType, add_group_vision_types, del_group_vision_types, set_group_vision_types,
    };
    use crate::aoi::{LOBBY_ROOM, LoadAnchor, Slot};
    use crate::authority::AuthorityRule;
    use crate::entity::{Motion, SpawnId, SpawnSpec, spawn_entities};
    use crate::kind::SceneKind;
    use crate::testing::{self, Harness};

    fn at(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    fn move_to(harness: &mut Harness, entity: Entity, pos: Vec3) {
        harness.world.get_mut::<Transform>(entity).unwrap().pos = pos;
    }

    fn id_of(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    fn appeared(harness: &mut Harness, to: Uid) -> Vec<u32> {
        harness
            .sent::<SceneEntityAppearNotify>()
            .into_iter()
            .filter(|(recipient, _)| *recipient == Recipient::Player(to))
            .flat_map(|(_, notify)| notify.entity_list)
            .map(|info| info.entity_id)
            .collect()
    }

    fn disappeared(harness: &mut Harness, to: Uid) -> Vec<u32> {
        harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .filter(|(recipient, _)| *recipient == Recipient::Player(to))
            .flat_map(|(_, notify)| notify.entity_list)
            .collect()
    }

    fn drain(harness: &mut Harness) {
        harness.clear_sent();
    }

    #[test]
    fn the_eye_follows_the_placed_current_avatar_not_the_team_record() {
        let mut harness = testing::harness();
        let owner = harness.entered_owner();
        let stray = harness.world.spawn_empty().id();
        harness.world.get_mut::<ActiveTeam>(owner).unwrap().current = stray;
        harness.settle();

        harness.tick();

        let view = harness.world.get::<PlayerView>(owner).unwrap();
        assert!(view.eye.is_some());
    }

    #[test]
    fn walking_across_a_cell_sends_disappear_before_appear() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, at(90.0, 10.0));
        let behind = harness.spawn_in(scene, EntityCategory::Monster, at(10.0, 10.0));
        let ahead = harness.spawn_in(scene, EntityCategory::Monster, at(190.0, 10.0));
        drain(&mut harness);

        move_to(&mut harness, avatar, at(110.0, 10.0));
        harness.tick();

        let kinds: Vec<_> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|sent| (sent.to, sent.packet))
            .collect();
        assert_eq!(kinds.len(), 2);
        let owner = Recipient::Player(harness.owner);
        let disappear = SceneEntityDisappearNotify::try_from(kinds[0].1.clone()).unwrap();
        assert_eq!(kinds[0].0, owner);
        assert_eq!(disappear.entity_list, [id_of(&harness, behind)]);
        assert_eq!(disappear.disappear_type, VisionType::MISS);
        let appear = SceneEntityAppearNotify::try_from(kinds[1].1.clone()).unwrap();
        assert_eq!(appear.entity_list[0].entity_id, id_of(&harness, ahead));
        assert_eq!(appear.appear_type, VisionType::MEET);
    }

    #[derive(Component)]
    struct Shuffled;

    #[test]
    fn monsters_walking_into_view_together_appear_in_entity_id_order() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(10.0, 10.0));
        let first = harness.spawn_in(scene, EntityCategory::Monster, at(400.0, 10.0));
        let second = harness.spawn_in(scene, EntityCategory::Monster, at(400.0, 20.0));
        // Out and back in moves `first` to the end of its table, behind `second`.
        harness.world.entity_mut(first).insert(Shuffled);
        harness.world.entity_mut(first).remove::<Shuffled>();
        drain(&mut harness);

        move_to(&mut harness, second, at(20.0, 10.0));
        move_to(&mut harness, first, at(30.0, 10.0));
        harness.tick();

        assert_eq!(
            appeared(&mut harness, testing::OWNER),
            [id_of(&harness, first), id_of(&harness, second)]
        );
    }

    #[test]
    fn a_monster_moving_out_of_range_disappears_for_that_player_only() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(10.0, 10.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, at(150.0, 10.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(70.0, 10.0));
        assert_eq!(
            viewers_of(&harness.world, monster),
            [harness.owner, Uid(20)]
        );
        drain(&mut harness);

        move_to(&mut harness, monster, at(130.0, 10.0));
        harness.tick();

        assert_eq!(
            disappeared(&mut harness, testing::OWNER),
            [id_of(&harness, monster)]
        );
        assert!(disappeared(&mut harness, Uid(20)).is_empty());
        assert_eq!(viewers_of(&harness.world, monster), [Uid(20)]);
    }

    #[test]
    fn another_players_avatar_stays_visible_across_the_scene() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        harness.add_player(Uid(20));
        let guest = harness.field_avatar(Uid(20), scene, at(0.0, 0.0));
        drain(&mut harness);

        move_to(&mut harness, guest, at(3000.0, -3000.0));
        harness.tick();

        assert!(disappeared(&mut harness, testing::OWNER).is_empty());
        assert_eq!(viewers_of(&harness.world, guest), [harness.owner, Uid(20)]);
    }

    #[test]
    fn inactive_views_receive_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let owner = harness.player(harness.owner);
        reset_view(&mut harness.world, owner);
        drain(&mut harness);

        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        harness.tick();

        assert!(appeared(&mut harness, testing::OWNER).is_empty());
        assert!(viewers_of(&harness.world, monster).is_empty());
    }

    #[test]
    fn a_scene_without_active_views_is_skipped() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        let owner = harness.player(harness.owner);
        reset_view(&mut harness.world, owner);
        drain(&mut harness);
        let recomputes = harness.world.resource::<AoiStats>().recomputes;

        move_to(&mut harness, avatar, at(500.0, 0.0));
        move_to(&mut harness, monster, at(500.0, 0.0));
        harness.tick();

        assert!(harness.world.resource_mut::<Outbox>().take().is_empty());
        assert_eq!(harness.world.resource::<AoiStats>().recomputes, recomputes);
    }

    #[test]
    fn the_anchor_follows_an_eye_move_inside_one_cell() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, at(1.0, 1.0));
        harness.tick();
        let owner = harness.player(harness.owner);
        assert_eq!(
            harness.world.get::<LoadAnchor>(owner).unwrap().pos,
            at(1.0, 1.0)
        );

        move_to(&mut harness, avatar, at(2.0, 3.0));
        harness.tick();

        let anchor = harness.world.get::<LoadAnchor>(owner).unwrap();
        assert_eq!(anchor.pos, at(2.0, 3.0));
        assert_eq!((anchor.scene, anchor.scene_id), (scene, SceneId(3)));
    }

    #[test]
    fn a_still_eye_leaves_the_anchor_unchanged() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(1.0, 1.0));
        harness.tick();
        let owner = harness.player(harness.owner);
        harness.world.clear_trackers();

        harness.tick();

        let anchor = harness.world.entity(owner).get_ref::<LoadAnchor>().unwrap();
        assert!(!anchor.is_changed());
    }

    #[test]
    fn viewers_of_lists_active_viewers_in_peer_order() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.add_player(Uid(30));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(30), scene, at(0.0, 0.0));
        harness.field_avatar(Uid(20), scene, at(0.0, 0.0));
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));

        assert_eq!(
            viewers_of(&harness.world, monster),
            [harness.owner, Uid(30), Uid(20)]
        );
        let away = harness.spawn_in(scene, EntityCategory::Monster, at(900.0, 0.0));
        assert!(viewers_of(&harness.world, away).is_empty());
    }

    #[test]
    fn a_changed_quest_fact_recomputes_that_players_view() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Npc,
            transform: Transform::default(),
            visibility: Visibility::Quest { quest: QuestId(3001), level: VisionLevel::Normal },
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        let npc = spawn_entities(&mut harness.world, vec![(None, spec)], MEET).unwrap()[0];
        harness.tick();
        drain(&mut harness);

        let owner = harness.player(harness.owner);
        harness
            .world
            .entity_mut(owner)
            .insert(ActiveParentQuests(BTreeSet::from([QuestId(3001)])));
        harness.tick();

        assert_eq!(
            appeared(&mut harness, testing::OWNER),
            [id_of(&harness, npc)]
        );
    }

    #[test]
    fn a_vision_type_member_appears_once_the_player_gains_its_type() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        drain(&mut harness);
        let tagged = harness.world.spawn(GroupVisionType(9)).id();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        let gadget =
            spawn_entities(&mut harness.world, vec![(Some(tagged), spec)], MEET).unwrap()[0];
        harness.tick();
        assert!(appeared(&mut harness, testing::OWNER).is_empty());

        let owner = harness.player(harness.owner);
        add_group_vision_types(&mut harness.world, owner, &BTreeSet::from([9]));
        harness.tick();
        assert_eq!(
            appeared(&mut harness, testing::OWNER),
            [id_of(&harness, gadget)]
        );

        del_group_vision_types(&mut harness.world, owner, &BTreeSet::from([9]));
        harness.tick();
        assert_eq!(
            disappeared(&mut harness, testing::OWNER),
            [id_of(&harness, gadget)]
        );
    }

    #[test]
    fn a_scene_change_resets_the_vision_types() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let owner = harness.player(harness.owner);
        set_group_vision_types(&mut harness.world, owner, BTreeSet::from([9]));

        reset_view(&mut harness.world, owner);

        let types = harness.world.get::<GroupVisionTypes>(owner).unwrap();
        assert_eq!(types.own(), &BTreeSet::from([1]));
    }

    #[derive(Resource, Default)]
    struct Exited(Vec<(Uid, Vec<Entity>)>);

    fn record_exit(world: &mut World, uid: Uid, entities: &[Entity]) {
        world
            .resource_mut::<Exited>()
            .0
            .push((uid, entities.to_vec()));
    }

    #[test]
    fn view_hooks_see_the_entities_that_left_a_view() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.world.init_resource::<Exited>();
        harness
            .world
            .resource_mut::<ViewHooks>()
            .exited
            .push(record_exit);
        let avatar = harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));

        move_to(&mut harness, avatar, at(900.0, 0.0));
        harness.tick();

        assert_eq!(
            harness.world.resource::<Exited>().0,
            [(harness.owner, vec![monster])]
        );
    }

    #[test]
    fn a_view_reset_misses_the_whole_view_then_runs_the_exit_hooks() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.world.init_resource::<Exited>();
        harness
            .world
            .resource_mut::<ViewHooks>()
            .exited
            .push(record_exit);
        let avatar = harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        drain(&mut harness);

        let owner = harness.player(harness.owner);
        reset_view(&mut harness.world, owner);

        let exited = &harness.world.resource::<Exited>().0;
        assert_eq!(exited.len(), 1);
        assert_eq!(exited[0].0, harness.owner);
        assert_eq!(
            BTreeSet::from_iter(exited[0].1.clone()),
            [avatar, monster].into()
        );
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].0, Recipient::Player(harness.owner));
        let mut ids = [id_of(&harness, avatar), id_of(&harness, monster)];
        ids.sort_unstable();
        assert_eq!(gone[0].1.entity_list, ids);
        assert_eq!(gone[0].1.disappear_type, VisionType::MISS);
    }

    #[test]
    fn vision_replace_no_notify_sends_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        drain(&mut harness);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        let silent = VisionContext { kind: VisionType::REPLACE_NO_NOTIFY, param: 0 };
        let monster = spawn_entities(&mut harness.world, vec![(None, spec)], silent).unwrap()[0];

        assert!(harness.world.resource_mut::<Outbox>().take().is_empty());
        assert_eq!(viewers_of(&harness.world, monster), [harness.owner]);
    }

    #[test]
    fn activating_a_view_shows_the_own_avatar_before_the_rest() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        let avatar = harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let owner = harness.player(harness.owner);
        set_visibility(&mut harness.world, avatar, Visibility::Hidden, MISS);
        reset_view(&mut harness.world, owner);
        drain(&mut harness);

        let transport = VisionContext { kind: VisionType::TRANSPORT, param: 0 };
        activate_view(&mut harness.world, owner, Some((avatar, transport)));

        let sent = harness.sent::<SceneEntityAppearNotify>();
        let lists: Vec<(VisionType, Vec<u32>)> = sent
            .into_iter()
            .map(|(_, notify)| {
                let ids = notify
                    .entity_list
                    .iter()
                    .map(|info| info.entity_id)
                    .collect();
                (notify.appear_type, ids)
            })
            .collect();
        assert_eq!(
            lists,
            [
                (VisionType::TRANSPORT, vec![id_of(&harness, avatar)]),
                (VisionType::MEET, vec![id_of(&harness, monster)]),
            ]
        );
    }

    #[test]
    fn a_moving_monster_appears_with_its_last_motion() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let avatar = harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(200.0, 0.0));
        harness.world.get_mut::<Motion>(monster).unwrap().state = MotionState::WALK;
        drain(&mut harness);

        move_to(&mut harness, avatar, at(150.0, 0.0));
        harness.tick();

        assert_eq!(
            appeared(&mut harness, testing::OWNER),
            [id_of(&harness, monster)]
        );
        let moves = harness.sent::<SceneEntityMoveNotify>();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].1.entity_id, id_of(&harness, monster));
    }

    fn spawn_member(harness: &mut Harness, scene: Entity, owner: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::WithOwner(owner),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };
        spawn_entities(&mut harness.world, vec![(None, spec)], MEET).unwrap()[0]
    }

    #[test]
    fn sight_group_members_follow_their_owner_in_and_out_of_view() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let hidden = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        set_visibility(&mut harness.world, hidden, Visibility::Hidden, MISS);
        let shield = spawn_member(&mut harness, scene, hidden);
        drain(&mut harness);

        let range = Visibility::Range(VisionLevel::Normal);
        set_visibility(&mut harness.world, hidden, range, MEET);
        assert_eq!(
            appeared(&mut harness, testing::OWNER),
            [id_of(&harness, hidden), id_of(&harness, shield)]
        );

        set_visibility(&mut harness.world, hidden, Visibility::Hidden, MISS);
        assert_eq!(
            disappeared(&mut harness, testing::OWNER),
            [id_of(&harness, hidden), id_of(&harness, shield)]
        );
    }

    #[test]
    fn a_despawned_owner_takes_its_sight_group_out_of_view() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));
        let monster = harness.spawn_in(scene, EntityCategory::Monster, at(0.0, 0.0));
        let shield = spawn_member(&mut harness, scene, monster);
        let shield_id = id_of(&harness, shield);
        assert_eq!(viewers_of(&harness.world, shield), [harness.owner]);
        drain(&mut harness);

        crate::entity::despawn_entities(&mut harness.world, &[monster], MISS);

        assert!(disappeared(&mut harness, testing::OWNER).contains(&shield_id));
        assert!(viewers_of(&harness.world, shield).is_empty());
    }

    #[test]
    fn a_room_move_from_a_player_without_control_is_ignored() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        harness.field_avatar(harness.owner, room, at(0.0, 0.0));
        harness.add_player(Uid(20));
        let guest_avatar = harness.field_avatar(Uid(20), room, at(0.0, 0.0));
        let lamp = harness.spawn_in(room, EntityCategory::Gadget, at(0.0, 0.0));
        drain(&mut harness);
        let ctx = |harness: &Harness, uid: Uid| HandlerCtx {
            uid,
            player: harness.player(uid),
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        let lamp_to_two = EntityMoveRoomNotify {
            entity_id: id_of(&harness, lamp),
            dest_room_id: 2,
            ..EntityMoveRoomNotify::default()
        };

        let guest_to_two = EntityMoveRoomNotify {
            entity_id: id_of(&harness, guest_avatar),
            dest_room_id: 2,
            ..EntityMoveRoomNotify::default()
        };

        let owner_ctx = ctx(&harness, harness.owner);
        on_entity_move_room(&mut harness.world, &owner_ctx, guest_to_two);
        harness.tick();
        assert_eq!(viewers_of(&harness.world, lamp), [harness.owner, Uid(20)]);

        let guest_ctx = ctx(&harness, Uid(20));
        on_entity_move_room(&mut harness.world, &guest_ctx, lamp_to_two.clone());
        assert_eq!(viewers_of(&harness.world, lamp), [harness.owner, Uid(20)]);
        on_entity_move_room(&mut harness.world, &owner_ctx, lamp_to_two);
        assert!(viewers_of(&harness.world, lamp).is_empty());
        assert_eq!(
            disappeared(&mut harness, testing::OWNER),
            [id_of(&harness, lamp)]
        );
    }

    #[test]
    fn a_gadget_moved_into_room_one_stays_in_sight_of_a_player_never_moved() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        harness.field_avatar(harness.owner, room, at(0.0, 0.0));
        let lyre = harness.spawn_in(room, EntityCategory::Gadget, at(0.0, 5.0));
        drain(&mut harness);

        move_room(&mut harness.world, lyre, LOBBY_ROOM);
        harness.tick();

        assert_eq!(viewers_of(&harness.world, lyre), [harness.owner]);
        assert!(disappeared(&mut harness, testing::OWNER).is_empty());
    }

    #[test]
    fn a_room_move_to_room_zero_is_ignored() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        harness.field_avatar(harness.owner, room, at(0.0, 0.0));
        let lamp = harness.spawn_in(room, EntityCategory::Gadget, at(0.0, 0.0));
        move_room(&mut harness.world, lamp, 2);
        drain(&mut harness);

        let to_zero = EntityMoveRoomNotify {
            entity_id: id_of(&harness, lamp),
            dest_room_id: 0,
            ..EntityMoveRoomNotify::default()
        };

        let ctx = harness.ctx(harness.owner);
        on_entity_move_room(&mut harness.world, &ctx, to_zero);

        let sight = harness.world.get::<SceneSight>(room).unwrap();
        assert_eq!(sight.placement(lamp).unwrap().at, Slot::Room(2));
    }

    fn spawn_with_room(harness: &mut Harness, scene: Entity, room: u32) -> Entity {
        let lamp = harness.world.spawn(SpawnRoom(room)).id();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Gadget,
            transform: Transform { pos: at(0.0, 5.0), rot: Vec3::ZERO },
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Host,
            id: SpawnId::Allocate,
        };

        spawn_entities(&mut harness.world, vec![(Some(lamp), spec)], MEET).unwrap()[0]
    }

    #[test]
    fn an_entity_spawned_into_a_room_is_seen_only_from_that_room() {
        let mut harness = testing::harness();
        let room = harness.scene(testing::ROOM, SceneKind::Room);
        let avatar = harness.field_avatar(harness.owner, room, at(0.0, 0.0));
        drain(&mut harness);

        let lamp = spawn_with_room(&mut harness, room, 2);
        harness.tick();
        assert!(viewers_of(&harness.world, lamp).is_empty());
        assert!(disappeared(&mut harness, testing::OWNER).is_empty());
        assert_eq!(room_of(&harness.world, lamp), 2);
        assert!(harness.world.get::<SpawnRoom>(lamp).is_none());

        move_room(&mut harness.world, avatar, 2);
        harness.tick();
        assert_eq!(viewers_of(&harness.world, lamp), [harness.owner]);
    }

    #[test]
    fn a_spawn_room_outside_a_room_scene_changes_nothing() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, at(0.0, 0.0));

        let lamp = spawn_with_room(&mut harness, scene, 2);
        harness.tick();

        assert_eq!(viewers_of(&harness.world, lamp), [harness.owner]);
        assert_eq!(room_of(&harness.world, lamp), 0);
    }
}
