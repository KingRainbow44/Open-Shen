use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    AuthorityChange, EntityAuthorityChangeNotify, RefreshEntityAuthNotify,
};
use open_shen_types::{EntityId, PeerId, Uid, UnixMillis};
use tracing::debug;

use crate::aoi::{PlayerView, ViewState, Visibility};
use crate::enter::ScenePresence;
use crate::entity::Transform;
use crate::ids::{InScene, entity_by_id};
use crate::info::build_entity_info;
use crate::location::PlayerLocation;
use crate::peer::{Peer, host_peer, peer_of, uid_of_peer};
use crate::scene::{SceneRoot, players_in_scene};
use crate::world::{WorldMode, WorldState};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Authority(pub PeerId);

/// Which client simulates the entity; the server only chooses, as official.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityRule {
    /// Never moves: avatars, team entities, client gadgets.
    Owner(Uid),
    /// Viewer at spawn, re-picked when the holder leaves, stops seeing it or goes silent in co-op.
    Viewer,
    Host,
    /// Held wherever this entity is held: a monster's weapons, as official moves them with it.
    Follow(Entity),
}

/// Official config `common` flags a `Viewer` entity's authority follows.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuthorityPrefs {
    /// `isForceRefreshAuthotiryToHost`: the scene owner takes it on coming into view.
    pub to_scene_owner: bool,
    /// `isRefreshAuthWhenAuthOutSight`: a re-pick takes the closest viewer, not the lowest RTT.
    pub closest: bool,
}

/// Official `setAuthorityPeerId` before `enterScene`: a `Viewer` spawn starts on this peer.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuthoritySeed(pub PeerId);

/// Official `canChangeAuthority` false: no rule, script or view moves the holder.
#[derive(Component, Clone, Copy, Debug)]
pub struct AuthorityLocked;

/// Official `Scene::onTimer`: 2 whole seconds since the player's last client packet.
const VALID_PING_SECS: u64 = 2;

/// Official `Scene::onTimer`: `playerEnter` starts the scene's `UnixTimer` at 1 s.
pub(crate) const STALE_CHECK_PERIOD: Duration = Duration::from_secs(1);

/// Official `last_force_refresh_authority_time_map_`: a stale player's re-pick waits over this.
const FORCED_REFRESH_GAP_MS: u64 = 3_000;

/// A forced or seeded `Viewer` holder, kept in the scene until it sees the entity or goes silent.
#[derive(Component, Clone, Copy, Debug)]
struct ForcedAuthority;

/// On a scene: when each stale player's holdings were last re-picked there.
#[derive(Component, Clone, Debug, Default)]
struct ForcedRefreshes(BTreeMap<Uid, UnixMillis>);

/// Each spawn's first holder; a seeded one is held as forced until its player sees it.
pub(crate) fn seat_spawned(world: &mut World, spawned: &[Entity]) {
    let players = Players::read(world);
    for entity in spawned {
        let viewers = players.viewers_of(world, *entity);
        let held = starting_authority(world, &players, *entity, &viewers);
        let seed = world.entity_mut(*entity).take::<AuthoritySeed>();
        match held {
            Some(peer) => world.entity_mut(*entity).insert(Authority(peer)),
            None => world.entity_mut(*entity).remove::<Authority>(),
        };

        // Official moves a seeded holder only on its `onExitPlayerView`, after a first sight.
        let seeded = seed.is_some_and(|seed| held == Some(seed.0));
        if seeded && movable(world, *entity) {
            world.entity_mut(*entity).insert(ForcedAuthority);
        }
    }
}

/// Official `beforeEnterPlayerView`, unannounced: an unheld entity's viewers and `entering` pick.
pub(crate) fn claim_authority(world: &mut World, claims: &[(Entity, Vec<Uid>)]) {
    let mut read: Option<(Players, Followers)> = None;
    for (entity, entering) in claims {
        if world.get::<Authority>(*entity).is_some() {
            continue;
        }

        let (players, followers) =
            read.get_or_insert_with(|| (Players::read(world), Followers::read(world)));
        let mut viewers = players.viewers_of(world, *entity);
        viewers.extend(entering);
        let Some(peer) = starting_authority(world, players, *entity, &viewers) else {
            continue;
        };

        world.entity_mut(*entity).insert(Authority(peer));
        for follower in followers.of(*entity) {
            world.entity_mut(*follower).insert(Authority(peer));
        }
    }
}

/// Official `beforeEnterPlayerView` at peer 0, once the entering player's view lists them.
pub(crate) fn claim_on_entering(world: &mut World, entering: &[Entity]) {
    let claims: Vec<(Entity, Vec<Uid>)> = entering
        .iter()
        .map(|entity| (*entity, Vec::new()))
        .collect();
    claim_authority(world, &claims);
}

/// Each leader's `Follow` entities, read once for a batch of claims or moves.
struct Followers(BTreeMap<Entity, Vec<Entity>>);

impl Followers {
    fn read(world: &World) -> Self {
        let mut by_leader: BTreeMap<Entity, Vec<Entity>> = BTreeMap::new();
        if let Some(mut ruled) = world.try_query::<(Entity, &AuthorityRule)>() {
            for (follower, rule) in ruled.iter(world) {
                if let AuthorityRule::Follow(leader) = *rule {
                    by_leader.entry(leader).or_default().push(follower);
                }
            }
        }

        Self(by_leader)
    }

    fn of(&self, leader: Entity) -> &[Entity] {
        self.0.get(&leader).map(Vec::as_slice).unwrap_or_default()
    }

    /// The leader's followers still in a scene, with their ids.
    fn placed(&self, world: &World, leader: Entity) -> Vec<(EntityId, Entity)> {
        self.of(leader)
            .iter()
            .filter_map(|follower| Some((world.get::<InScene>(*follower)?.id, *follower)))
            .collect()
    }
}

fn starting_authority(
    world: &World,
    players: &Players,
    entity: Entity,
    viewers: &[Uid],
) -> Option<PeerId> {
    match *world.get::<AuthorityRule>(entity)? {
        AuthorityRule::Owner(uid) => peer_of(world, uid),
        AuthorityRule::Host => host_peer(world),
        AuthorityRule::Viewer => world
            .get::<AuthoritySeed>(entity)
            .map(|seed| seed.0)
            .or_else(|| group_holder(world, entity))
            .or_else(|| claimant(world, players, entity, viewers)),
        AuthorityRule::Follow(leader) => leader_holder(world, leader),
    }
}

/// Official `addEntityInSightGroup`: a member joins on its group's holder.
fn group_holder(world: &World, entity: Entity) -> Option<PeerId> {
    leader_holder(world, group_root(world, entity)?)
}

fn group_root(world: &World, entity: Entity) -> Option<Entity> {
    match *world.get::<Visibility>(entity)? {
        Visibility::WithOwner(root) => Some(root),
        _ => None,
    }
}

/// Official `beforeEnterPlayerView` for a held force-to-host entity; prior viewers hear the move.
pub(crate) fn owner_comes_into_view(world: &mut World, uid: Uid, entering: &[Entity]) {
    let Some(peer) = peer_of(world, uid) else {
        return;
    };

    let taken: Vec<Entity> = entering
        .iter()
        .copied()
        .filter(|entity| goes_to_owner(world, *entity, uid, peer))
        .collect();
    if taken.is_empty() {
        return;
    }

    let players = Players::read(world);
    let followers = Followers::read(world);
    let mut told: BTreeMap<Uid, Vec<(EntityId, Entity, PeerId)>> = BTreeMap::new();
    for entity in taken {
        let Some(in_scene) = world.get::<InScene>(entity).copied() else {
            continue;
        };
        let mut changed = Vec::new();
        hand_over(world, &followers, entity, in_scene.id, peer, &mut changed);
        // The owner's view lists it already; its own appear carries the new holder.
        for viewer in players.viewers_of(world, entity) {
            if viewer != uid {
                told.entry(viewer).or_default().extend(&changed);
            }
        }
    }
    for (viewer, changed) in told {
        let notify = change_notify(world, changed);
        send(world, Recipient::Player(viewer), notify);
    }
}

fn goes_to_owner(world: &World, entity: Entity, uid: Uid, peer: PeerId) -> bool {
    let held = world.get::<Authority>(entity).map(|held| held.0);
    let viewer_ruled = world.get::<AuthorityRule>(entity) == Some(&AuthorityRule::Viewer);

    to_scene_owner(world, entity)
        && viewer_ruled
        && world.get::<AuthorityLocked>(entity).is_none()
        && held.is_some_and(|held| held != peer)
        && scene_owner(world, entity) == Some(uid)
}

fn to_scene_owner(world: &World, entity: Entity) -> bool {
    world
        .get::<AuthorityPrefs>(entity)
        .is_some_and(|prefs| prefs.to_scene_owner)
}

fn scene_owner(world: &World, entity: Entity) -> Option<Uid> {
    let scene = world.get::<InScene>(entity)?.scene;
    world.get::<SceneRoot>(scene).map(|root| root.owner)
}

/// `entity` and its followers to `peer`, each change added to `changed`.
fn hand_over(
    world: &mut World,
    followers: &Followers,
    entity: Entity,
    id: EntityId,
    peer: PeerId,
    changed: &mut Vec<(EntityId, Entity, PeerId)>,
) {
    world.entity_mut(entity).insert(Authority(peer));
    changed.push((id, entity, peer));
    for (id, follower) in followers.placed(world, entity) {
        world.entity_mut(follower).insert(Authority(peer));
        changed.push((id, follower, peer));
    }
}

/// Re-picks where the rule asks and tells each viewer its changes in one notify.
pub fn refresh_authority(world: &mut World) {
    let mut ruled = world.query_filtered::<(
        Entity,
        &AuthorityRule,
        Option<&Authority>,
        Has<ForcedAuthority>,
        &InScene,
    ), Without<AuthorityLocked>>();
    let mut ruled: Vec<(Entity, AuthorityRule, Option<PeerId>, bool, InScene)> = ruled
        .iter(world)
        .map(|(entity, rule, held, forced, in_scene)| {
            (entity, *rule, held.map(|held| held.0), forced, *in_scene)
        })
        .collect();
    // Roots before members, leaders before followers: each reads where its lead went this pass.
    ruled.sort_by_key(|(entity, rule, ..)| {
        let member = group_root(world, *entity).is_some();
        (matches!(rule, AuthorityRule::Follow(_)), member)
    });
    let players = Players::read(world);
    let mut changes = Vec::new();
    for (entity, rule, held, forced, in_scene) in ruled {
        let wanted = wanted_authority(world, &players, entity, rule, held, forced, in_scene.scene);
        if forced && (held != wanted || holder_sees(world, &players, entity, held)) {
            world.entity_mut(entity).remove::<ForcedAuthority>();
        }
        if held == wanted {
            continue;
        }
        // Peer 0 announces nobody: official `refreshAuthority` with no candidate left.
        let announced = match wanted {
            Some(peer) => {
                world.entity_mut(entity).insert(Authority(peer));
                peer
            }
            None => {
                world.entity_mut(entity).remove::<Authority>();
                PeerId(0)
            }
        };
        changes.push((in_scene.id, entity, announced));
    }
    announce(world, &players, changes);
}

/// Wall timer, official `Scene::onTimer` in co-op: a stale player's holdings go to the best viewer.
pub(crate) fn refresh_stale_holders(world: &mut World, _: Fired) {
    if world.resource::<WorldState>().mode != WorldMode::Multi {
        return;
    }

    let mut scenes = world.query_filtered::<Entity, With<SceneRoot>>();
    let scenes: Vec<Entity> = scenes.iter(world).collect();
    for scene in scenes {
        for uid in due_for_refresh(world, scene) {
            refresh_held_by(world, scene, uid);
        }
    }
}

/// The players in `scene` with a stale ping and no re-pick there in the last 3 s, stamped now.
fn due_for_refresh(world: &mut World, scene: Entity) -> Vec<Uid> {
    let now = world.resource::<WallClock>().now();
    let index = world.resource::<PlayerIndex>();
    let stale: Vec<Uid> = players_in_scene(world, scene)
        .into_iter()
        .filter(|uid| {
            index
                .get(*uid)
                .is_some_and(|player| !pinged_lately(world, player))
        })
        .collect();
    if stale.is_empty() {
        return stale;
    }

    let mut stamps = world
        .get::<ForcedRefreshes>(scene)
        .cloned()
        .unwrap_or_default();
    // Wrapping like official's u64, so a stamp left ahead by a clock rewind is due at once.
    let due: Vec<Uid> = stale
        .into_iter()
        .filter(|uid| {
            let last = stamps.0.get(uid).map_or(0, |at| at.0);
            now.0.wrapping_sub(last) > FORCED_REFRESH_GAP_MS
        })
        .collect();
    for uid in &due {
        stamps.0.insert(*uid, now);
    }
    world.entity_mut(scene).insert(stamps);

    due
}

/// Forgets `uid`'s re-pick stamp in `scene`: a rejoin starts with none.
pub(crate) fn player_left(world: &mut World, scene: Entity, uid: Uid) {
    if let Some(mut stamps) = world.get_mut::<ForcedRefreshes>(scene) {
        stamps.0.remove(&uid);
    }
}

/// Official `refreshAuthorityByPeerId`: every unlocked `Viewer` entity `uid` holds in `scene`.
fn refresh_held_by(world: &mut World, scene: Entity, uid: Uid) {
    let Some(peer) = peer_of(world, uid) else {
        return;
    };

    let held = held_in(world, scene, peer);
    let root_of = sight_group_roots(world, scene);
    let players = Players::read(world);
    let followers = Followers::read(world);
    let mut groups = BTreeSet::new();
    let mut changed = Vec::new();
    for (entity, id) in held {
        if let Some(root) = root_of.get(&entity) {
            groups.insert(*root);
            continue;
        }
        let viewers = players.viewers_of(world, entity);
        if unseen(world, entity, &viewers) {
            re_hold(world, &followers, entity, id, None, &mut changed);
            continue;
        }
        // None only with no connected viewer and no host here: the tick would claim peer 0 back.
        let Some(next) = successor(world, &players, entity, &viewers) else {
            continue;
        };
        if next != peer {
            re_hold(world, &followers, entity, id, Some(next), &mut changed);
        }
    }
    for root in groups {
        refresh_sight_group(world, &players, &followers, &root_of, root, &mut changed);
    }

    announce(world, &players, changed);
}

fn held_in(world: &mut World, scene: Entity, peer: PeerId) -> Vec<(Entity, EntityId)> {
    let mut ruled = world
        .query_filtered::<(Entity, &AuthorityRule, &Authority, &InScene), Without<AuthorityLocked>>(
        );
    ruled
        .iter(world)
        .filter(|(_, rule, held, in_scene)| {
            **rule == AuthorityRule::Viewer && held.0 == peer && in_scene.scene == scene
        })
        .map(|(entity, _, _, in_scene)| (entity, in_scene.id))
        .collect()
}

/// Official `EntitySightGroup`: each `WithOwner` member and its root to the root.
fn sight_group_roots(world: &mut World, scene: Entity) -> BTreeMap<Entity, Entity> {
    let mut placed = world.query::<(Entity, &Visibility, &InScene)>();
    let mut root_of = BTreeMap::new();
    for (entity, visibility, in_scene) in placed.iter(world) {
        let Visibility::WithOwner(root) = *visibility else {
            continue;
        };
        if in_scene.scene == scene {
            root_of.insert(entity, root);
            root_of.insert(root, root);
        }
    }

    root_of
}

/// Official `EntitySightGroup::refreshAuthority`: one holder for the root and every member.
fn refresh_sight_group(
    world: &mut World,
    players: &Players,
    followers: &Followers,
    root_of: &BTreeMap<Entity, Entity>,
    root: Entity,
    changed: &mut Vec<(EntityId, Entity, PeerId)>,
) {
    let viewers = players.viewers_of(world, root);
    let next = if unseen(world, root, &viewers) {
        None
    } else if let Some(peer) = group_successor(world, players, root, &viewers) {
        Some(peer)
    } else {
        return;
    };

    let members: Vec<Entity> = root_of
        .iter()
        .filter(|(_, of)| **of == root)
        .map(|(member, _)| *member)
        .collect();
    for member in members {
        let viewer_ruled = world.get::<AuthorityRule>(member) == Some(&AuthorityRule::Viewer);
        let movable = viewer_ruled && world.get::<AuthorityLocked>(member).is_none();
        let Some(in_scene) = world.get::<InScene>(member).copied() else {
            continue;
        };
        if movable && world.get::<Authority>(member).map(|held| held.0) != next {
            re_hold(world, followers, member, in_scene.id, next, changed);
        }
    }
}

/// A re-pick's move, which drops any forced hold; None leaves it and its followers to nobody.
fn re_hold(
    world: &mut World,
    followers: &Followers,
    entity: Entity,
    id: EntityId,
    peer: Option<PeerId>,
    changed: &mut Vec<(EntityId, Entity, PeerId)>,
) {
    world.entity_mut(entity).remove::<ForcedAuthority>();
    match peer {
        Some(peer) => hand_over(world, followers, entity, id, peer, changed),
        None => release(world, followers, entity, id, changed),
    }
}

/// `entity` and its followers to nobody, each change added to `changed` as peer 0.
fn release(
    world: &mut World,
    followers: &Followers,
    entity: Entity,
    id: EntityId,
    changed: &mut Vec<(EntityId, Entity, PeerId)>,
) {
    world.entity_mut(entity).remove::<Authority>();
    changed.push((id, entity, PeerId(0)));
    for (id, follower) in followers.placed(world, entity) {
        world.entity_mut(follower).remove::<Authority>();
        changed.push((id, follower, PeerId(0)));
    }
}

/// Every player in peer order, read once: a query per ruled entity outweighed the whole tick.
struct Players {
    /// The players `viewers_of` reads: an active view, in its order.
    viewing: Vec<(Uid, Entity)>,
    /// Each player's scene.
    present: Vec<(Uid, Entity)>,
}

impl Players {
    fn read(world: &World) -> Self {
        let mut viewing = Vec::new();
        if let Some(mut views) =
            world.try_query::<(Entity, &PlayerUid, &PlayerView, Option<&Peer>)>()
        {
            for (player, uid, view, peer) in views.iter(world) {
                if view.state == ViewState::Active {
                    viewing.push((peer.map(|peer| peer.0), uid.0, player));
                }
            }
        }
        viewing.sort_by_key(|(peer, uid, _)| (peer.is_none(), *peer, *uid));

        let mut present = Vec::new();
        if let Some(mut players) = world.try_query::<(&PlayerUid, &ScenePresence)>() {
            for (uid, presence) in players.iter(world) {
                present.push((uid.0, presence.scene));
            }
        }

        Self {
            viewing: viewing
                .into_iter()
                .map(|(_, uid, player)| (uid, player))
                .collect(),
            present,
        }
    }

    /// What `viewers_of` answers for `entity`, from views read before.
    fn viewers_of(&self, world: &World, entity: Entity) -> Vec<Uid> {
        let sees = |player: Entity| {
            world
                .get::<PlayerView>(player)
                .is_some_and(|view| view.visible.contains_key(&entity))
        };
        self.viewing
            .iter()
            .filter(|(_, player)| sees(*player))
            .map(|(uid, _)| *uid)
            .collect()
    }

    fn in_scene(&self, scene: Entity, uid: Uid) -> bool {
        self.present
            .iter()
            .any(|(present, at)| *present == uid && *at == scene)
    }
}

/// Official `notifyAuthorityChanged`: one notify per viewer; a follower's go to its leader's.
fn announce(world: &mut World, players: &Players, changed: Vec<(EntityId, Entity, PeerId)>) {
    let mut told: BTreeMap<Uid, Vec<(EntityId, Entity, PeerId)>> = BTreeMap::new();
    for change in changed {
        let seen = match world.get::<AuthorityRule>(change.1) {
            Some(AuthorityRule::Follow(leader)) => *leader,
            _ => change.1,
        };
        for viewer in players.viewers_of(world, seen) {
            told.entry(viewer).or_default().push(change);
        }
    }

    for (viewer, changed) in told {
        let notify = change_notify(world, changed);
        send(world, Recipient::Player(viewer), notify);
    }
}

/// The changes sorted by entity id.
fn change_notify(
    world: &World,
    mut changed: Vec<(EntityId, Entity, PeerId)>,
) -> EntityAuthorityChangeNotify {
    changed.sort_by_key(|(id, _, _)| *id);
    let authority_change_list = changed
        .into_iter()
        .map(|(id, entity, peer)| AuthorityChange {
            entity_authority_info: build_entity_info(world, entity).entity_authority_info,
            authority_peer_id: peer.0,
            entity_id: id.raw(),
            ..AuthorityChange::default()
        })
        .collect();
    EntityAuthorityChangeNotify {
        authority_change_list,
        ..EntityAuthorityChangeNotify::default()
    }
}

/// Official `batchRefreshAuthority` to a player with followers; true only for an unlocked `Viewer`.
pub fn force_authority(world: &mut World, entity: Entity, peer: PeerId) -> bool {
    let viewer_ruled = world.get::<AuthorityRule>(entity) == Some(&AuthorityRule::Viewer);
    if !viewer_ruled || world.get::<AuthorityLocked>(entity).is_some() {
        return false;
    }
    let Some(in_scene) = world.get::<InScene>(entity).copied() else {
        return false;
    };
    if world.get::<Authority>(entity) == Some(&Authority(peer)) {
        world.entity_mut(entity).insert(ForcedAuthority);
        return true;
    }

    world.entity_mut(entity).insert(ForcedAuthority);
    let followers = Followers::read(world);
    let mut changed = Vec::new();
    hand_over(world, &followers, entity, in_scene.id, peer, &mut changed);
    let players = Players::read(world);
    announce(world, &players, changed);

    true
}

/// Lifts `AuthorityLocked` and any forced hold, so the next refresh treats it as any viewer's.
pub fn unlock_authority(world: &mut World, entity: Entity) {
    world
        .entity_mut(entity)
        .remove::<(AuthorityLocked, ForcedAuthority)>();
}

/// Official `onRefreshEntityAuthNotify` drops a longer list whole; the 7.2 client warns past it.
const MAX_CLIENT_REFRESH: usize = 20;

/// Official `onRefreshEntityAuthNotify`: re-picks each listed closest-preferring entity in order.
pub(crate) fn on_refresh_entity_auth(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: RefreshEntityAuthNotify,
) {
    let Some(presence) = world.get::<ScenePresence>(ctx.player).copied() else {
        debug!("{} asked for an authority refresh outside a scene", ctx.uid);
        return;
    };

    let listed = notify.entity_id_list.len();
    if listed > MAX_CLIENT_REFRESH {
        debug!(
            "{} asked to refresh the authority of {listed} entities",
            ctx.uid
        );
        return;
    }

    let mut read: Option<(BTreeMap<Entity, Entity>, Players, Followers)> = None;
    let mut changed = Vec::new();
    for raw in notify.entity_id_list {
        let id = EntityId::from_raw(raw);
        let Some(entity) = entity_by_id(world, presence.scene, id) else {
            debug!("{} asked to refresh unknown entity {raw:#x}", ctx.uid);
            break;
        };
        let closest = world
            .get::<AuthorityPrefs>(entity)
            .is_some_and(|prefs| prefs.closest);
        if !closest {
            debug!("{} may not refresh the authority of {entity}", ctx.uid);
            break;
        }
        if !movable(world, entity) {
            continue;
        }

        let (root_of, players, followers) = read.get_or_insert_with(|| {
            let root_of = sight_group_roots(world, presence.scene);
            (root_of, Players::read(world), Followers::read(world))
        });
        // Official `refreshAuthority` leaves a sight group member to its group.
        if !root_of.contains_key(&entity) {
            re_pick(world, players, followers, entity, id, &mut changed);
        }
    }

    if let Some((_, players, _)) = read {
        announce(world, &players, changed);
    }
}

/// Official `canChangeAuthority`: an unlocked `Viewer` entity.
fn movable(world: &World, entity: Entity) -> bool {
    world.get::<AuthorityRule>(entity) == Some(&AuthorityRule::Viewer)
        && world.get::<AuthorityLocked>(entity).is_none()
}

/// No connected viewer keeps the holder: official sets peer 0, which the next appear claims back.
fn re_pick(
    world: &mut World,
    players: &Players,
    followers: &Followers,
    entity: Entity,
    id: EntityId,
    changed: &mut Vec<(EntityId, Entity, PeerId)>,
) {
    let viewers = players.viewers_of(world, entity);
    let (fresh, stale) = connected(world, &viewers);
    if fresh.is_empty() && stale.is_empty() {
        return;
    }

    let Some(next) = successor(world, players, entity, &viewers) else {
        return;
    };
    if world.get::<Authority>(entity) == Some(&Authority(next)) {
        return;
    }

    re_hold(world, followers, entity, id, Some(next), changed);
}

fn wanted_authority(
    world: &World,
    players: &Players,
    entity: Entity,
    rule: AuthorityRule,
    held: Option<PeerId>,
    forced: bool,
    scene: Entity,
) -> Option<PeerId> {
    match rule {
        AuthorityRule::Owner(uid) => peer_of(world, uid),
        AuthorityRule::Host => host_peer(world),
        AuthorityRule::Viewer => {
            // Official `EntitySightGroup::refreshAuthority`: a member goes where its root went.
            if let Some(group) = group_holder(world, entity).filter(|_| !forced) {
                return Some(group);
            }
            let viewers = players.viewers_of(world, entity);
            let holder = held.and_then(|peer| uid_of_peer(world, peer));
            // Hidden never enters a view (official shows a dropped weapon): no view event moves it.
            let hidden = world.get::<Visibility>(entity) == Some(&Visibility::Hidden);
            let keeps = holder.is_some_and(|holder| {
                viewers.contains(&holder) || ((forced || hidden) && players.in_scene(scene, holder))
            });
            if keeps {
                return held;
            }
            // Official `onExitPlayerView` with no viewer left: peer 0, claimed by the next appear.
            if unseen(world, entity, &viewers) {
                return None;
            }
            if held.is_none() {
                return claimant(world, players, entity, &viewers);
            }
            successor(world, players, entity, &viewers)
        }
        AuthorityRule::Follow(leader) => leader_holder(world, leader),
    }
}

fn leader_holder(world: &World, leader: Entity) -> Option<PeerId> {
    world.get::<Authority>(leader).map(|held| held.0)
}

fn holder_sees(world: &World, players: &Players, entity: Entity, held: Option<PeerId>) -> bool {
    held.and_then(|peer| uid_of_peer(world, peer))
        .is_some_and(|holder| players.viewers_of(world, entity).contains(&holder))
}

/// Official `refreshAuthority`: connected viewers only, a stale ping ranked last, then `best`.
fn successor(world: &World, players: &Players, entity: Entity, viewers: &[Uid]) -> Option<PeerId> {
    let (fresh, stale) = connected(world, viewers);

    best(world, entity, &fresh)
        .or_else(|| best(world, entity, &stale))
        .and_then(|uid| peer_of(world, uid))
        .or_else(|| host_in_scene(world, players, entity))
}

/// As `successor`, by RTT alone: official's sight group ignores its members' config.
fn group_successor(
    world: &World,
    players: &Players,
    root: Entity,
    viewers: &[Uid],
) -> Option<PeerId> {
    let (fresh, stale) = connected(world, viewers);

    fastest(world, &fresh)
        .or_else(|| fastest(world, &stale))
        .and_then(|uid| peer_of(world, uid))
        .or_else(|| host_in_scene(world, players, root))
}

/// The connected viewers, split into those with a fresh ping and those without.
fn connected(world: &World, viewers: &[Uid]) -> (Vec<Uid>, Vec<Uid>) {
    let index = world.resource::<PlayerIndex>();
    let mut fresh = Vec::new();
    let mut stale = Vec::new();
    for uid in viewers {
        let Some(player) = index.get(*uid) else {
            continue;
        };
        if world.get::<Disconnected>(player).is_some() {
            continue;
        }
        if pinged_lately(world, player) {
            fresh.push(*uid);
        } else {
            stale.push(*uid);
        }
    }

    (fresh, stale)
}

/// Official `getIsValidForAuthority`: a client packet within 2 whole seconds; none yet counts.
fn pinged_lately(world: &World, player: Entity) -> bool {
    let Some(LastPing(at)) = world.get::<LastPing>(player).copied() else {
        return true;
    };
    let now = world.resource::<WallClock>().now();
    now.as_secs().saturating_sub(at.as_secs()) <= VALID_PING_SECS
}

/// The lowest RTT, unmeasured last and ties in peer order; the closest for a flagged entity.
fn best(world: &World, entity: Entity, viewers: &[Uid]) -> Option<Uid> {
    let closest = world
        .get::<AuthorityPrefs>(entity)
        .is_some_and(|prefs| prefs.closest);
    if closest {
        return nearest(world, entity, viewers);
    }

    fastest(world, viewers)
}

fn fastest(world: &World, viewers: &[Uid]) -> Option<Uid> {
    let index = world.resource::<PlayerIndex>();
    let rtt_ms = |uid: Uid| {
        index
            .get(uid)
            .and_then(|player| world.get::<PlayerRtt>(player))
            .map_or(u32::MAX, |rtt| rtt.0)
    };
    viewers.iter().copied().min_by_key(|uid| rtt_ms(*uid))
}

/// The scene owner among the viewers for a force-to-host entity, else the nearest viewer.
fn claimant(world: &World, players: &Players, entity: Entity, viewers: &[Uid]) -> Option<PeerId> {
    if unseen(world, entity, viewers) {
        return None;
    }

    let owner = scene_owner(world, entity).filter(|owner| viewers.contains(owner));
    if let Some(owner) = owner.filter(|_| to_scene_owner(world, entity)) {
        return peer_of(world, owner);
    }

    nearest(world, entity, viewers)
        .and_then(|uid| peer_of(world, uid))
        .or_else(|| host_in_scene(world, players, entity))
}

/// The viewer standing closest; none when the entity has no position.
fn nearest(world: &World, entity: Entity, viewers: &[Uid]) -> Option<Uid> {
    let at = world.get::<Transform>(entity)?.pos;
    let index = world.resource::<PlayerIndex>();
    viewers
        .iter()
        .filter_map(|uid| {
            let location = world.get::<PlayerLocation>(index.get(*uid)?)?;
            Some((location.pos.distance_squared(at), *uid))
        })
        .min_by(|(left, _), (right, _)| left.total_cmp(right))
        .map(|(_, uid)| uid)
}

/// Official peer 0 for a `Viewer` entity nobody sees; a hidden one never enters a view to claim.
fn unseen(world: &World, entity: Entity, viewers: &[Uid]) -> bool {
    viewers.is_empty() && world.get::<Visibility>(entity) != Some(&Visibility::Hidden)
}

fn host_in_scene(world: &World, players: &Players, entity: Entity) -> Option<PeerId> {
    let host = host_peer(world)?;
    let scene = world.get::<InScene>(entity)?.scene;
    let host_uid = uid_of_peer(world, host)?;
    players.in_scene(scene, host_uid).then_some(host)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        EntityAuthorityChangeNotify, SceneEntityAppearNotify, SceneEntityInfo, SceneMonsterInfo,
        scene_entity_info,
    };
    use open_shen_types::{EntityCategory, UnixMillis, Vec3};

    use super::*;
    use crate::aoi::{Visibility, VisionLevel, viewers_of};
    use crate::entity::{SpawnId, SpawnSpec, Transform, VisionContext, spawn_entities};
    use crate::ids::InScene;
    use crate::info::InfoHooks;
    use crate::peer::release_peer;
    use crate::testing;
    use crate::world::set_mode;

    /// What world-gadget's monster hook writes into `SceneMonsterInfo`.
    fn monster_authority(world: &World, entity: Entity, info: &mut SceneEntityInfo) {
        let monster = SceneMonsterInfo {
            authority_peer_id: world.get::<Authority>(entity).map_or(0, |held| held.0.0),
            ..SceneMonsterInfo::default()
        };
        info.entity = Some(scene_entity_info::Entity::Monster(monster));
    }

    /// Each appear of `entity` in send order, with the `authority_peer_id` it carried.
    fn appeared_authority(harness: &mut testing::Harness, entity: Entity) -> Vec<(Recipient, u32)> {
        let id = harness.world.get::<InScene>(entity).unwrap().id.raw();
        let mut shown = Vec::new();
        for (to, notify) in harness.sent::<SceneEntityAppearNotify>() {
            for info in notify.entity_list {
                if info.entity_id != id {
                    continue;
                }
                let peer = match info.entity {
                    Some(scene_entity_info::Entity::Monster(monster)) => monster.authority_peer_id,
                    _ => 0,
                };
                shown.push((to.clone(), peer));
            }
        }

        shown
    }

    fn changed_peers(notify: &EntityAuthorityChangeNotify) -> Vec<(u32, u32)> {
        let changes = notify.authority_change_list.iter();
        changes
            .map(|change| (change.entity_id, change.authority_peer_id))
            .collect()
    }

    fn spawn_viewer_monster(harness: &mut testing::Harness, scene: Entity, pos: Vec3) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform {
                pos,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Viewer,
            id: SpawnId::Allocate,
        };
        spawn_entities(
            &mut harness.world,
            vec![(None, spec)],
            VisionContext {
                kind: open_shen_proto::game::VisionType::MEET,
                param: 0,
            },
        )
        .unwrap()[0]
    }

    fn spawn_follower(harness: &mut testing::Harness, scene: Entity, leader: Entity) -> Entity {
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Weapon,
            transform: Transform::default(),
            visibility: Visibility::Hidden,
            authority: AuthorityRule::Follow(leader),
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };

        spawn_entities(&mut harness.world, vec![(None, spec)], meet).unwrap()[0]
    }

    fn spawn_preferring(
        harness: &mut testing::Harness,
        scene: Entity,
        pos: Vec3,
        prefs: AuthorityPrefs,
    ) -> Entity {
        let entity = harness.world.spawn(prefs).id();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform {
                pos,
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Viewer,
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };

        spawn_entities(&mut harness.world, vec![(Some(entity), spec)], meet).unwrap()[0]
    }

    fn spawn_seeded(harness: &mut testing::Harness, scene: Entity, seed: PeerId) -> Entity {
        let entity = harness.world.spawn(AuthoritySeed(seed)).id();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Viewer,
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };

        spawn_entities(&mut harness.world, vec![(Some(entity), spec)], meet).unwrap()[0]
    }

    const TO_OWNER: AuthorityPrefs = AuthorityPrefs {
        to_scene_owner: true,
        closest: false,
    };

    const CLOSEST: AuthorityPrefs = AuthorityPrefs {
        to_scene_owner: false,
        closest: true,
    };

    fn set_rtt(harness: &mut testing::Harness, uid: Uid, rtt_ms: u32) {
        let player = harness.player(uid);
        harness.world.entity_mut(player).insert(PlayerRtt(rtt_ms));
    }

    /// Guest 20 holds both monsters by the origin; the owner and guest 30 stay in view.
    fn three_viewers() -> (testing::Harness, Entity, Entity, Entity) {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(5.0, 0.0, 0.0));
        harness.add_player(Uid(30));
        harness.field_avatar(Uid(30), scene, Vec3::new(10.0, 0.0, 0.0));
        let plain = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        let closest = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        for monster in [plain, closest] {
            let held = harness.world.get::<Authority>(monster);
            assert_eq!(held, Some(&Authority(PeerId(2))));
        }

        (harness, guest, plain, closest)
    }

    /// The owner far off and a guest by the origin, so a monster there starts on the guest.
    fn guest_held_monster() -> (testing::Harness, Entity, Entity, Entity) {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(100.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);

        (harness, scene, guest, monster)
    }

    #[test]
    fn a_follower_starts_on_its_leaders_holder() {
        let (mut harness, scene, _, monster) = guest_held_monster();

        let weapon = spawn_follower(&mut harness, scene, monster);

        assert_eq!(
            harness.world.get::<Authority>(weapon),
            Some(&Authority(PeerId(2)))
        );
    }

    #[test]
    fn a_follower_moves_with_its_leader_in_the_same_notify() {
        let (mut harness, guest, monster, closest) = three_viewers();
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        let weapon = spawn_follower(&mut harness, scene, monster);
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.sent::<EntityAuthorityChangeNotify>();

        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        for entity in [monster, weapon] {
            let held = harness.world.get::<Authority>(entity);
            assert_eq!(held, Some(&Authority(PeerId(1))));
        }
        let id = |entity| harness.world.get::<InScene>(entity).unwrap().id.raw();
        let all = vec![(id(monster), 1), (id(closest), 3), (id(weapon), 1)];
        let told: Vec<(Recipient, Vec<(u32, u32)>)> = harness
            .sent::<EntityAuthorityChangeNotify>()
            .into_iter()
            .map(|(to, notify)| (to, changed_peers(&notify)))
            .collect();
        let each = |uid| (Recipient::Player(uid), all.clone());
        assert_eq!(told, [each(harness.owner), each(Uid(30))]);
    }

    #[test]
    fn forcing_a_leader_takes_its_followers_along() {
        let (mut harness, scene, _, monster) = guest_held_monster();
        let weapon = spawn_follower(&mut harness, scene, monster);
        harness.sent::<EntityAuthorityChangeNotify>();

        assert!(force_authority(&mut harness.world, monster, PeerId(1)));

        assert_eq!(
            harness.world.get::<Authority>(weapon),
            Some(&Authority(PeerId(1)))
        );
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<(Recipient, usize)> = sent
            .iter()
            .map(|(to, notify)| (to.clone(), notify.authority_change_list.len()))
            .collect();
        assert_eq!(told, [(Recipient::Player(Uid(20)), 2)]);
        assert!(!force_authority(&mut harness.world, weapon, PeerId(2)));
    }

    #[test]
    fn forcing_moves_a_viewer_entity_once_and_never_an_owned_one() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let host_avatar = harness.field_avatar(harness.owner, scene, Vec3::new(100.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        harness.sent::<EntityAuthorityChangeNotify>();

        assert!(force_authority(&mut harness.world, monster, PeerId(1)));
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
        let id = harness.world.get::<InScene>(monster).unwrap().id.raw();
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<(Recipient, u32, u32)> = sent
            .iter()
            .map(|(to, notify)| {
                let change = &notify.authority_change_list[0];
                (to.clone(), change.entity_id, change.authority_peer_id)
            })
            .collect();
        assert_eq!(told, [(Recipient::Player(Uid(20)), id, 1)]);

        assert!(force_authority(&mut harness.world, monster, PeerId(1)));
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        assert!(!force_authority(&mut harness.world, host_avatar, PeerId(2)));
        assert_eq!(
            harness.world.get::<Authority>(host_avatar),
            Some(&Authority(PeerId(1)))
        );
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn a_forced_holder_keeps_the_entity_unseen_until_it_has_seen_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(500.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(viewers_of(&harness.world, monster), [Uid(20)]);
        assert!(force_authority(&mut harness.world, monster, PeerId(1)));
        harness.sent::<EntityAuthorityChangeNotify>();

        harness.tick();
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        harness.world.get_mut::<Transform>(monster).unwrap().pos = Vec3::new(490.0, 0.0, 0.0);
        harness.tick();
        assert_eq!(viewers_of(&harness.world, monster), [harness.owner]);
        harness.world.get_mut::<Transform>(monster).unwrap().pos = Vec3::ZERO;
        harness.tick();
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );
    }

    #[test]
    fn a_force_to_host_entity_goes_to_the_owner_in_view_and_only_prior_viewers_hear_it() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(160.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let forced = spawn_preferring(&mut harness, scene, Vec3::ZERO, TO_OWNER);
        let plain = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        for monster in [forced, plain] {
            let held = harness.world.get::<Authority>(monster);
            assert_eq!(held, Some(&Authority(PeerId(2))));
        }
        harness.sent::<EntityAuthorityChangeNotify>();
        harness.sent::<SceneEntityAppearNotify>();

        for monster in [forced, plain] {
            harness.world.get_mut::<Transform>(monster).unwrap().pos = Vec3::new(85.0, 0.0, 0.0);
        }
        harness.tick();

        assert_eq!(viewers_of(&harness.world, forced), [harness.owner, Uid(20)]);
        let held = |entity| harness.world.get::<Authority>(entity).copied();
        assert_eq!(held(forced), Some(Authority(PeerId(1))));
        assert_eq!(held(plain), Some(Authority(PeerId(2))));
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<(Recipient, u32, u32)> = sent
            .iter()
            .flat_map(|(to, notify)| {
                let changes = notify.authority_change_list.iter();
                changes.map(|change| (to.clone(), change.entity_id, change.authority_peer_id))
            })
            .collect();
        let id = harness.world.get::<InScene>(forced).unwrap().id.raw();
        assert_eq!(told, [(Recipient::Player(Uid(20)), id, 1)]);
        let shown = appeared_authority(&mut harness, forced);
        assert_eq!(shown, [(Recipient::Player(harness.owner), 1)]);
    }

    #[test]
    fn a_force_to_host_entity_spawned_in_the_owners_view_starts_on_the_owner() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        harness.sent::<EntityAuthorityChangeNotify>();

        let monster = spawn_preferring(&mut harness, scene, Vec3::ZERO, TO_OWNER);

        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
        harness.tick();
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn a_holder_leaving_passes_to_the_lowest_rtt_viewer_or_the_closest_when_flagged() {
        let measured = |owner_rtt: u32, third_rtt: u32| {
            let (mut harness, guest, plain, closest) = three_viewers();
            let owner = harness.owner;
            set_rtt(&mut harness, owner, owner_rtt);
            set_rtt(&mut harness, Uid(30), third_rtt);
            re_pick(harness, guest, [plain, closest])
        };

        assert_eq!(measured(50, 120), [1, 3]);
        assert_eq!(measured(120, 50), [3, 3]);
    }

    #[test]
    fn a_viewer_with_no_rtt_yet_ranks_after_a_measured_one_and_ties_keep_peer_order() {
        let successor = |rtt_of_30: Option<u32>| {
            let (mut harness, guest, plain, _) = three_viewers();
            if let Some(rtt_ms) = rtt_of_30 {
                set_rtt(&mut harness, Uid(30), rtt_ms);
            }
            let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
            harness.join(guest, dungeon);
            refresh_authority(&mut harness.world);
            harness.world.get::<Authority>(plain).copied()
        };

        assert_eq!(successor(None), Some(Authority(PeerId(1))));
        assert_eq!(successor(Some(120)), Some(Authority(PeerId(3))));
    }

    /// Guest 20 leaves `three_viewers`; the plain and the closest monster's new holders.
    fn re_pick(mut harness: testing::Harness, guest: Entity, monsters: [Entity; 2]) -> [u32; 2] {
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);
        monsters.map(|monster| harness.world.get::<Authority>(monster).unwrap().0.0)
    }

    #[test]
    fn a_re_pick_skips_a_disconnected_viewer_however_close_or_quick() {
        let (mut harness, guest, plain, closest) = three_viewers();
        let owner = harness.owner;
        set_rtt(&mut harness, owner, 120);
        set_rtt(&mut harness, Uid(30), 50);
        let third = harness.player(Uid(30));
        harness.world.entity_mut(third).insert(Disconnected);

        assert_eq!(re_pick(harness, guest, [plain, closest]), [1, 1]);
    }

    #[test]
    fn a_re_pick_ranks_a_viewer_whose_last_ping_is_over_two_seconds_old_last() {
        let pinged = |owner_ago_ms: u64, third_ago_ms: u64, owner_rtt: u32, third_rtt: u32| {
            let (mut harness, guest, plain, closest) = three_viewers();
            let now = harness.world.resource::<WallClock>().now().0;
            for (uid, ago_ms, rtt_ms) in [
                (harness.owner, owner_ago_ms, owner_rtt),
                (Uid(30), third_ago_ms, third_rtt),
            ] {
                set_rtt(&mut harness, uid, rtt_ms);
                let player = harness.player(uid);
                // On a second boundary, so 2 000 ms ago is exactly 2 whole seconds ago.
                let last = LastPing(UnixMillis(now - now % 1_000 - ago_ms));
                harness.world.entity_mut(player).insert(last);
            }
            re_pick(harness, guest, [plain, closest])
        };

        assert_eq!(pinged(3_000, 0, 50, 120), [3, 3]);
        assert_eq!(pinged(0, 3_000, 120, 50), [1, 1]);
        assert_eq!(pinged(0, 2_000, 120, 50), [3, 3]);
    }

    fn advance(world: &mut World, ms: u64) {
        let now = world.resource::<WallClock>().now().0;
        world.resource_mut::<WallClock>().set(UnixMillis(now + ms));
        fire_due(world, &mut |_| {});
    }

    fn holders(harness: &testing::Harness, monsters: [Entity; 2]) -> [u32; 2] {
        monsters.map(|monster| harness.world.get::<Authority>(monster).unwrap().0.0)
    }

    fn ping(harness: &mut testing::Harness, player: Entity, ago_ms: u64) {
        let now = harness.world.resource::<WallClock>().now().0;
        let last = LastPing(UnixMillis(now - ago_ms));
        harness.world.entity_mut(player).insert(last);
    }

    /// `three_viewers` in co-op, guest 20 silent for 3 s, the others measured and pinged just now.
    fn stale_guest(owner_rtt: u32, third_rtt: u32) -> (testing::Harness, [Entity; 2]) {
        let (mut harness, guest, plain, closest) = three_viewers();
        set_mode(&mut harness.world, WorldMode::Multi);
        for (uid, rtt_ms) in [(harness.owner, owner_rtt), (Uid(30), third_rtt)] {
            set_rtt(&mut harness, uid, rtt_ms);
            let player = harness.player(uid);
            ping(&mut harness, player, 0);
        }
        ping(&mut harness, guest, 3_000);
        harness.sent::<EntityAuthorityChangeNotify>();

        (harness, [plain, closest])
    }

    #[test]
    fn a_holder_moving_every_100_ms_keeps_its_entities_until_silent_for_three_seconds() {
        let (mut harness, guest, plain, closest) = three_viewers();
        set_mode(&mut harness.world, WorldMode::Multi);
        let monsters = [plain, closest];
        harness.sent::<EntityAuthorityChangeNotify>();

        // Movement every 100 ms: the game stamps `LastPing` on any client packet.
        for _ in 0..50 {
            advance(&mut harness.world, 100);
            ping(&mut harness, guest, 0);
        }
        assert_eq!(holders(&harness, monsters), [2, 2]);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        advance(&mut harness.world, 1_000);
        advance(&mut harness.world, 1_000);
        assert_eq!(holders(&harness, monsters), [2, 2]);

        advance(&mut harness.world, 1_000);
        assert_eq!(holders(&harness, monsters), [1, 3]);
    }

    #[test]
    fn a_holder_whose_ping_goes_stale_hands_its_entities_on_within_a_second() {
        let (mut harness, monsters) = stale_guest(50, 120);

        advance(&mut harness.world, 1_000);

        assert_eq!(holders(&harness, monsters), [1, 3]);
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<(Recipient, usize)> = sent
            .iter()
            .map(|(to, notify)| (to.clone(), notify.authority_change_list.len()))
            .collect();
        let each = |uid| (Recipient::Player(uid), 2);
        assert_eq!(told, [each(harness.owner), each(Uid(20)), each(Uid(30))]);
    }

    #[test]
    fn a_stale_holder_is_re_picked_only_in_co_op_and_at_most_every_three_seconds() {
        let (mut harness, monsters) = stale_guest(50, 120);
        set_mode(&mut harness.world, WorldMode::Single);
        advance_others_talking(&mut harness);
        assert_eq!(holders(&harness, monsters), [2, 2]);

        set_mode(&mut harness.world, WorldMode::Multi);
        advance_others_talking(&mut harness);
        assert_eq!(holders(&harness, monsters), [1, 3]);

        for monster in monsters {
            assert!(force_authority(&mut harness.world, monster, PeerId(2)));
        }
        for _ in 0..3 {
            advance_others_talking(&mut harness);
            assert_eq!(holders(&harness, monsters), [2, 2]);
        }
        advance_others_talking(&mut harness);
        assert_eq!(holders(&harness, monsters), [1, 3]);
    }

    /// One second on, the owner and player 30 still talking, so only guest 20 goes stale.
    fn advance_others_talking(harness: &mut testing::Harness) {
        for uid in [harness.owner, Uid(30)] {
            let player = harness.player(uid);
            ping(harness, player, 0);
        }
        advance(&mut harness.world, 1_000);
    }

    /// A `Viewer` monster at the origin in `owner`'s sight group.
    fn spawn_member(
        harness: &mut testing::Harness,
        owner: Entity,
        prefs: AuthorityPrefs,
    ) -> Entity {
        let scene = harness.world.get::<InScene>(owner).unwrap().scene;
        let entity = harness.world.spawn(prefs).id();
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Monster,
            transform: Transform::default(),
            visibility: Visibility::WithOwner(owner),
            authority: AuthorityRule::Viewer,
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };

        spawn_entities(&mut harness.world, vec![(Some(entity), spec)], meet).unwrap()[0]
    }

    #[test]
    fn a_stale_holders_sight_group_moves_whole_to_the_lowest_rtt_viewer() {
        let (mut harness, [summoner, _]) = stale_guest(50, 120);
        let summon = spawn_member(&mut harness, summoner, CLOSEST);
        assert_eq!(holders(&harness, [summoner, summon]), [2, 2]);

        advance(&mut harness.world, 1_000);

        assert_eq!(holders(&harness, [summoner, summon]), [1, 1]);
    }

    #[test]
    fn leaving_a_scene_drops_the_players_re_pick_stamp_there() {
        let (mut harness, [monster, _]) = stale_guest(50, 120);
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        advance(&mut harness.world, 1_000);
        let stamped = |harness: &testing::Harness| {
            let stamps = harness.world.get::<ForcedRefreshes>(scene);
            stamps.is_some_and(|stamps| stamps.0.contains_key(&Uid(20)))
        };
        assert!(stamped(&harness));

        let guest = harness.player(Uid(20));
        let vision = VisionContext {
            kind: open_shen_proto::game::VisionType::REMOVE,
            param: 0,
        };
        crate::enter::membership::leave_scene(&mut harness.world, guest, vision);

        assert!(!stamped(&harness));
    }

    #[test]
    fn the_stale_timer_leaves_a_locked_entity_with_its_holder() {
        let (mut harness, [locked, closest]) = stale_guest(50, 120);
        harness.world.entity_mut(locked).insert(AuthorityLocked);

        advance(&mut harness.world, 1_000);

        assert_eq!(holders(&harness, [locked, closest]), [2, 3]);
    }

    #[test]
    fn a_stale_sole_viewer_keeps_its_entity_and_nobody_hears_of_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(500.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(viewers_of(&harness.world, monster), [Uid(20)]);
        set_mode(&mut harness.world, WorldMode::Multi);
        ping(&mut harness, guest, 3_000);
        harness.sent::<EntityAuthorityChangeNotify>();

        advance(&mut harness.world, 1_000);

        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn the_stale_timer_moves_a_follower_with_its_leader() {
        let (mut harness, [monster, _]) = stale_guest(50, 120);
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        let weapon = spawn_follower(&mut harness, scene, monster);

        advance(&mut harness.world, 1_000);

        assert_eq!(holders(&harness, [monster, weapon]), [1, 1]);
    }

    #[test]
    fn a_followers_change_reaches_its_leaders_viewers_not_its_own() {
        let (mut harness, guest, monster, _) = three_viewers();
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        harness.add_player(Uid(40));
        harness.field_avatar(Uid(40), scene, Vec3::new(1_000.0, 0.0, 0.0));
        let far_off = SpawnSpec {
            scene,
            category: EntityCategory::Weapon,
            transform: Transform {
                pos: Vec3::new(1_000.0, 0.0, 0.0),
                rot: Vec3::ZERO,
            },
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Follow(monster),
            id: SpawnId::Allocate,
        };
        let meet = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };
        let weapon = spawn_entities(&mut harness.world, vec![(None, far_off)], meet).unwrap()[0];
        assert_eq!(viewers_of(&harness.world, weapon), [Uid(40)]);
        harness.sent::<EntityAuthorityChangeNotify>();

        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        let weapon_id = harness.world.get::<InScene>(weapon).unwrap().id.raw();
        let told: Vec<(Recipient, bool)> = harness
            .sent::<EntityAuthorityChangeNotify>()
            .into_iter()
            .map(|(to, notify)| {
                let changes = changed_peers(&notify);
                (to, changes.contains(&(weapon_id, 1)))
            })
            .collect();
        let each = |uid| (Recipient::Player(uid), true);
        assert_eq!(told, [each(harness.owner), each(Uid(30))]);
    }

    #[test]
    fn an_authority_change_reaches_only_the_entitys_viewers() {
        let (mut harness, guest, monster, _) = three_viewers();
        let scene = harness.world.get::<InScene>(monster).unwrap().scene;
        harness.add_player(Uid(40));
        harness.field_avatar(Uid(40), scene, Vec3::new(1_000.0, 0.0, 0.0));
        harness.sent::<EntityAuthorityChangeNotify>();

        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<Recipient> = sent.into_iter().map(|(to, _)| to).collect();
        let each = Recipient::Player;
        assert_eq!(told, [each(harness.owner), each(Uid(30))]);
    }

    #[test]
    fn a_holder_out_of_view_leaves_the_entity_to_whoever_returns_first_unannounced() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        let host = harness.player(harness.owner);
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        let held = |harness: &testing::Harness| harness.world.get::<Authority>(monster).copied();
        assert_eq!(held(&harness), Some(Authority(PeerId(2))));
        harness.clear_sent();

        crate::aoi::reset_view(&mut harness.world, host);
        crate::aoi::reset_view(&mut harness.world, guest);
        harness.tick();
        assert_eq!(held(&harness), None);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        crate::aoi::activate_view(&mut harness.world, host, None);
        harness.tick();
        assert_eq!(held(&harness), Some(Authority(PeerId(1))));
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
        let shown = appeared_authority(&mut harness, monster);
        assert_eq!(shown, [(Recipient::Player(harness.owner), 1)]);

        crate::aoi::activate_view(&mut harness.world, guest, None);
        harness.tick();
        assert_eq!(held(&harness), Some(Authority(PeerId(1))));
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
        let shown = appeared_authority(&mut harness, monster);
        assert_eq!(shown, [(Recipient::Player(Uid(20)), 1)]);
    }

    #[test]
    fn a_locked_entity_keeps_its_holder_against_every_move_until_unlocked() {
        let (mut harness, _, guest, monster) = guest_held_monster();
        harness
            .world
            .entity_mut(monster)
            .insert((AuthorityLocked, TO_OWNER));
        harness.sent::<EntityAuthorityChangeNotify>();

        assert!(!force_authority(&mut harness.world, monster, PeerId(1)));
        harness.world.get_mut::<Transform>(monster).unwrap().pos = Vec3::new(100.0, 0.0, 0.0);
        harness.tick();
        assert_eq!(viewers_of(&harness.world, monster), [harness.owner]);
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        harness
            .world
            .entity_mut(monster)
            .remove::<AuthorityLocked>();
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
    }

    #[test]
    fn unlocking_drops_a_forced_holder_that_no_longer_sees_the_entity() {
        let (mut harness, _, _, monster) = guest_held_monster();
        assert!(force_authority(&mut harness.world, monster, PeerId(1)));
        harness.world.entity_mut(monster).insert(AuthorityLocked);
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );

        unlock_authority(&mut harness.world, monster);
        refresh_authority(&mut harness.world);

        assert!(harness.world.get::<AuthorityLocked>(monster).is_none());
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );
    }

    fn raw_id(harness: &testing::Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    fn client_refresh(harness: &mut testing::Harness, from: Uid, entity_id_list: Vec<u32>) {
        let ctx = harness.ctx(from);
        let notify = RefreshEntityAuthNotify {
            entity_id_list,
            ..RefreshEntityAuthNotify::default()
        };
        on_refresh_entity_auth(&mut harness.world, &ctx, notify);
    }

    /// No entity holds it: id indexes start at 1.
    const UNKNOWN_ID: u32 = 0;

    /// Guest 30 steps nearer the origin than `three_viewers`' holder 20.
    fn step_third_closer(harness: &mut testing::Harness) {
        let third = harness.player(Uid(30));
        let mut location = harness.world.get_mut::<PlayerLocation>(third).unwrap();
        location.pos = Vec3::new(1.0, 0.0, 0.0);
        harness.sent::<EntityAuthorityChangeNotify>();
    }

    fn third_steps_closer() -> (testing::Harness, Entity, Entity) {
        let (mut harness, _, plain, closest) = three_viewers();
        step_third_closer(&mut harness);

        (harness, plain, closest)
    }

    fn holder(harness: &testing::Harness, entity: Entity) -> u32 {
        harness.world.get::<Authority>(entity).unwrap().0.0
    }

    #[test]
    fn a_client_refresh_hands_a_closest_flagged_entity_to_the_nearest_viewer() {
        let (mut harness, plain, closest) = third_steps_closer();

        let id = raw_id(&harness, closest);
        client_refresh(&mut harness, Uid(20), vec![id]);

        assert_eq!((holder(&harness, closest), holder(&harness, plain)), (3, 2));
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let told: Vec<(Recipient, Vec<(u32, u32)>)> = sent
            .iter()
            .map(|(to, notify)| (to.clone(), changed_peers(notify)))
            .collect();
        let viewers = [harness.owner, Uid(20), Uid(30)];
        let each_viewer = viewers.map(|uid| (Recipient::Player(uid), vec![(id, 3)]));
        assert_eq!(told, each_viewer);
    }

    #[test]
    fn a_client_refresh_ends_at_the_first_unknown_or_unflagged_id() {
        let (mut harness, _, plain, closest) = three_viewers();
        let scene = harness.world.get::<InScene>(plain).unwrap().scene;
        let later = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        let [plain_id, closest_id, later_id] =
            [plain, closest, later].map(|entity| raw_id(&harness, entity));
        step_third_closer(&mut harness);

        client_refresh(&mut harness, Uid(20), vec![plain_id, closest_id]);
        client_refresh(&mut harness, Uid(20), vec![UNKNOWN_ID, closest_id]);
        assert_eq!(holder(&harness, closest), 2);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());

        client_refresh(&mut harness, Uid(20), vec![closest_id, plain_id, later_id]);
        assert_eq!((holder(&harness, closest), holder(&harness, later)), (3, 2));
    }

    #[test]
    fn a_client_refresh_of_over_twenty_ids_is_dropped_whole() {
        let (mut harness, _, closest) = third_steps_closer();
        let id = raw_id(&harness, closest);

        client_refresh(&mut harness, Uid(20), vec![id; 21]);
        assert_eq!(holder(&harness, closest), 2);

        client_refresh(&mut harness, Uid(20), vec![id; 20]);
        assert_eq!(holder(&harness, closest), 3);
    }

    #[test]
    fn a_client_refresh_skips_a_locked_or_sight_grouped_entity_and_goes_on() {
        let (mut harness, _, plain, closest) = three_viewers();
        let scene = harness.world.get::<InScene>(plain).unwrap().scene;
        let locked = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        harness.world.entity_mut(locked).insert(AuthorityLocked);
        let root = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        let member = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        harness
            .world
            .entity_mut(member)
            .insert(Visibility::WithOwner(root));
        step_third_closer(&mut harness);

        let skipped = [locked, root, member];
        let mut ids: Vec<u32> = skipped
            .iter()
            .map(|entity| raw_id(&harness, *entity))
            .collect();
        ids.push(raw_id(&harness, closest));
        client_refresh(&mut harness, Uid(20), ids);

        assert_eq!(skipped.map(|entity| holder(&harness, entity)), [2, 2, 2]);
        assert_eq!(holder(&harness, closest), 3);
    }

    #[test]
    fn a_client_refresh_moves_followers_with_their_leader() {
        let (mut harness, _, closest) = third_steps_closer();
        let scene = harness.world.get::<InScene>(closest).unwrap().scene;
        let weapon = spawn_follower(&mut harness, scene, closest);
        harness.sent::<EntityAuthorityChangeNotify>();

        let id = raw_id(&harness, closest);
        client_refresh(&mut harness, Uid(20), vec![id]);

        assert_eq!(
            (holder(&harness, closest), holder(&harness, weapon)),
            (3, 3)
        );
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let both = vec![(id, 3), (raw_id(&harness, weapon), 3)];
        assert!(sent.iter().all(|(_, notify)| changed_peers(notify) == both));
        assert_eq!(sent.len(), 3);
    }

    #[test]
    fn a_client_refresh_keeps_a_forced_hold_on_the_same_holder_and_drops_it_on_a_move() {
        let (mut harness, _, _, closest) = three_viewers();
        assert!(force_authority(&mut harness.world, closest, PeerId(2)));
        let id = raw_id(&harness, closest);

        client_refresh(&mut harness, Uid(20), vec![id]);
        assert_eq!(holder(&harness, closest), 2);
        assert!(harness.world.get::<ForcedAuthority>(closest).is_some());

        step_third_closer(&mut harness);
        client_refresh(&mut harness, Uid(20), vec![id]);
        assert_eq!(holder(&harness, closest), 3);
        assert!(harness.world.get::<ForcedAuthority>(closest).is_none());
    }

    #[test]
    fn a_client_refresh_prefers_a_fresh_ping_to_a_nearer_stale_one() {
        let (mut harness, guest, _, closest) = three_viewers();
        step_third_closer(&mut harness);
        let third = harness.player(Uid(30));
        for player in [guest, third] {
            ping(&mut harness, player, 8_000);
        }

        let id = raw_id(&harness, closest);
        client_refresh(&mut harness, Uid(20), vec![id]);

        assert_eq!(holder(&harness, closest), 1);
    }

    #[test]
    fn a_client_refresh_of_an_entity_nobody_sees_leaves_it_unheld_unannounced() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(500.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_preferring(&mut harness, scene, Vec3::ZERO, CLOSEST);
        harness.world.get_mut::<Transform>(monster).unwrap().pos = Vec3::new(250.0, 0.0, 0.0);
        harness.tick();
        assert!(viewers_of(&harness.world, monster).is_empty());
        assert_eq!(harness.world.get::<Authority>(monster), None);
        harness.sent::<EntityAuthorityChangeNotify>();

        let (owner, id) = (harness.owner, raw_id(&harness, monster));
        client_refresh(&mut harness, owner, vec![id]);

        assert_eq!(harness.world.get::<Authority>(monster), None);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn a_client_refresh_from_a_player_outside_a_scene_is_ignored() {
        let (mut harness, _, closest) = third_steps_closer();
        harness.add_player(Uid(40));

        let id = raw_id(&harness, closest);
        client_refresh(&mut harness, Uid(40), vec![id]);

        assert_eq!(holder(&harness, closest), 2);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn owner_rule_follows_the_owner_peer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let guest = harness.add_player(Uid(20));
        let avatar = harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        assert_eq!(
            harness.world.get::<Authority>(avatar),
            Some(&Authority(PeerId(2)))
        );

        release_peer(&mut harness.world, guest);
        harness.add_player(Uid(30));
        crate::peer::assign_peer(&mut harness.world, guest).unwrap();
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(avatar),
            Some(&Authority(PeerId(3)))
        );
    }

    #[test]
    fn viewer_rule_picks_the_nearest_viewer_at_spawn() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(100.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));

        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );
    }

    #[test]
    fn a_spawned_monster_appears_to_every_viewer_with_the_nearest_viewers_peer() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        harness.sent::<SceneEntityAppearNotify>();

        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);

        let shown = appeared_authority(&mut harness, monster);
        assert_eq!(
            shown,
            [
                (Recipient::Player(harness.owner), 2),
                (Recipient::Player(Uid(20)), 2)
            ]
        );
        harness.tick();
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn authority_moves_only_when_the_holder_stops_seeing_the_entity() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);

        harness
            .world
            .entity_mut(guest)
            .get_mut::<crate::location::PlayerLocation>()
            .unwrap()
            .pos = Vec3::new(500.0, 0.0, 0.0);
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );

        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(1)))
        );
    }

    #[test]
    fn a_departed_owners_entity_loses_authority_instead_of_passing_to_the_next_peer() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::ZERO);
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Gadget,
            transform: Transform::default(),
            visibility: Visibility::Range(VisionLevel::Normal),
            authority: AuthorityRule::Owner(Uid(20)),
            id: SpawnId::Allocate,
        };
        let vision = VisionContext {
            kind: open_shen_proto::game::VisionType::MEET,
            param: 0,
        };
        let gadget = spawn_entities(&mut harness.world, vec![(None, spec)], vision).unwrap()[0];
        harness.sent::<EntityAuthorityChangeNotify>();

        release_peer(&mut harness.world, guest);
        harness
            .world
            .entity_mut(guest)
            .remove::<crate::enter::ScenePresence>();
        let third = harness.add_player(Uid(30));
        harness.join(third, scene);
        refresh_authority(&mut harness.world);

        assert_eq!(harness.world.get::<Authority>(gadget), None);
        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        let to_owner: Vec<&EntityAuthorityChangeNotify> = sent
            .iter()
            .filter(|(to, _)| *to == Recipient::Player(harness.owner))
            .map(|(_, notify)| notify)
            .collect();
        assert_eq!(to_owner.len(), 1);
        let id = harness.world.get::<InScene>(gadget).unwrap().id.raw();
        let cleared = to_owner[0]
            .authority_change_list
            .iter()
            .any(|change| (change.entity_id, change.authority_peer_id) == (id, 0));
        assert!(cleared);
    }

    #[test]
    fn a_viewer_entity_never_falls_back_to_a_host_in_another_scene() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.field_avatar(harness.owner, dungeon, Vec3::ZERO);
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(
            harness.world.get::<Authority>(monster),
            Some(&Authority(PeerId(2)))
        );

        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);
        assert_eq!(harness.world.get::<Authority>(monster), None);
        let empty = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(harness.world.get::<Authority>(empty), None);
    }

    fn walk_avatar(harness: &mut testing::Harness, avatar: Entity, pos: Vec3) {
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = pos;
        harness.tick();
    }

    /// Each entity's holder, 0 for none.
    fn peers(harness: &testing::Harness, entities: [Entity; 2]) -> [u32; 2] {
        entities.map(|entity| {
            let held = harness.world.get::<Authority>(entity);
            held.map_or(0, |held| held.0.0)
        })
    }

    #[test]
    fn a_holder_walking_away_unseen_frees_the_entity_for_the_next_viewers_appear() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        let host = harness.field_avatar(harness.owner, scene, Vec3::new(10.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        let far_off = Vec3::new(1_000.0, 0.0, 0.0);
        let guest = harness.field_avatar(Uid(20), scene, far_off);
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        let weapon = spawn_follower(&mut harness, scene, monster);
        assert_eq!(peers(&harness, [monster, weapon]), [1, 1]);
        harness.clear_sent();

        walk_avatar(&mut harness, host, Vec3::new(0.0, 0.0, 1_000.0));
        assert!(viewers_of(&harness.world, monster).is_empty());
        assert_eq!(peers(&harness, [monster, weapon]), [0, 0]);
        walk_avatar(&mut harness, guest, Vec3::new(10.0, 0.0, 0.0));

        let shown = appeared_authority(&mut harness, monster);
        assert_eq!(shown, [(Recipient::Player(Uid(20)), 2)]);
        assert_eq!(peers(&harness, [monster, weapon]), [2, 2]);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn a_sight_group_member_spawns_on_its_groups_holder_unannounced() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(5.0, 0.0, 0.0));
        let summoner = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert!(force_authority(&mut harness.world, summoner, PeerId(1)));
        harness.clear_sent();

        let summon = spawn_member(&mut harness, summoner, AuthorityPrefs::default());
        harness.tick();

        let shown = appeared_authority(&mut harness, summon);
        let each = |uid| (Recipient::Player(uid), 1);
        assert_eq!(shown, [each(harness.owner), each(Uid(20))]);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn a_seeded_spawn_appears_on_its_seed_unannounced() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        harness.clear_sent();

        let summon = spawn_seeded(&mut harness, scene, PeerId(1));
        harness.tick();

        let shown = appeared_authority(&mut harness, summon);
        let each = |uid| (Recipient::Player(uid), 1);
        assert_eq!(shown, [each(harness.owner), each(Uid(20))]);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
        assert!(harness.world.get::<AuthoritySeed>(summon).is_none());
    }

    #[test]
    fn a_seed_that_does_not_see_its_spawn_keeps_it_until_it_has_seen_it() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(500.0, 0.0, 0.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        harness.clear_sent();

        let summon = spawn_seeded(&mut harness, scene, PeerId(1));
        harness.tick();

        assert_eq!(viewers_of(&harness.world, summon), [Uid(20)]);
        assert_eq!(
            harness.world.get::<Authority>(summon),
            Some(&Authority(PeerId(1)))
        );
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn an_unheld_entity_coming_into_view_goes_to_the_nearest_of_all_its_viewers() {
        let mut harness = testing::harness();
        harness
            .world
            .resource_mut::<InfoHooks>()
            .entity
            .push(monster_authority);
        let scene = harness.big_world();
        let host = harness.field_avatar(harness.owner, scene, Vec3::new(0.0, 0.0, 1_000.0));
        harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(5.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        harness.world.entity_mut(monster).remove::<Authority>();
        let owner = harness.player(harness.owner);
        let near = Vec3::new(30.0, 0.0, 0.0);
        harness.world.get_mut::<PlayerLocation>(owner).unwrap().pos = near;
        harness.clear_sent();

        walk_avatar(&mut harness, host, near);

        let shown = appeared_authority(&mut harness, monster);
        assert_eq!(shown, [(Recipient::Player(harness.owner), 2)]);
    }

    #[test]
    fn an_entity_spawned_where_nobody_sees_it_starts_unheld() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(1_000.0, 0.0, 0.0));

        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        let weapon = spawn_follower(&mut harness, scene, monster);

        assert_eq!(peers(&harness, [monster, weapon]), [0, 0]);
    }

    #[test]
    fn the_stale_timer_leaves_an_entity_nobody_sees_unheld() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(10.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(20.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::new(1_000.0, 0.0, 0.0));
        harness
            .world
            .entity_mut(monster)
            .insert(Authority(PeerId(2)));
        set_mode(&mut harness.world, WorldMode::Multi);
        let owner = harness.player(harness.owner);
        ping(&mut harness, owner, 0);
        ping(&mut harness, guest, 3_000);

        advance(&mut harness.world, 1_000);

        assert_eq!(harness.world.get::<Authority>(monster), None);
    }

    #[test]
    fn a_sight_group_member_is_re_picked_with_its_root() {
        let (mut harness, guest, summoner, _) = three_viewers();
        let owner = harness.owner;
        set_rtt(&mut harness, owner, 50);
        set_rtt(&mut harness, Uid(30), 120);
        let summon = spawn_member(&mut harness, summoner, CLOSEST);
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);

        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        assert_eq!(holders(&harness, [summoner, summon]), [1, 1]);
    }

    #[test]
    fn a_holder_leaving_the_scene_with_no_other_viewer_leaves_the_entity_unheld() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.field_avatar(harness.owner, scene, Vec3::new(1_000.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::new(10.0, 0.0, 0.0));
        let monster = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        assert_eq!(holder(&harness, monster), 2);
        harness.sent::<EntityAuthorityChangeNotify>();

        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        assert_eq!(harness.world.get::<Authority>(monster), None);
        assert!(harness.sent::<EntityAuthorityChangeNotify>().is_empty());
    }

    #[test]
    fn authority_changes_of_one_call_go_out_as_one_notify() {
        let mut harness = testing::harness();
        let scene = harness.big_world();
        harness.field_avatar(harness.owner, scene, Vec3::new(30.0, 0.0, 0.0));
        let guest = harness.add_player(Uid(20));
        harness.field_avatar(Uid(20), scene, Vec3::ZERO);
        let first = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        let second = spawn_viewer_monster(&mut harness, scene, Vec3::ZERO);
        harness.sent::<EntityAuthorityChangeNotify>();

        let dungeon = harness.scene(testing::DUNGEON, crate::kind::SceneKind::Dungeon);
        harness.join(guest, dungeon);
        refresh_authority(&mut harness.world);

        let sent = harness.sent::<EntityAuthorityChangeNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Player(harness.owner));
        let changed: Vec<(u32, u32)> = sent[0]
            .1
            .authority_change_list
            .iter()
            .map(|change| (change.entity_id, change.authority_peer_id))
            .collect();
        let id = |entity| harness.world.get::<InScene>(entity).unwrap().id.raw();
        assert_eq!(changed, [(id(first), 1), (id(second), 1)]);
    }
}
