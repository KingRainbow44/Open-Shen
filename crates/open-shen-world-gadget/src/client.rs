//! Gadgets the client creates and destroys itself: bullets, arrows, fields and summons.

use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::world::DeferredWorld;
use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    ClientGadgetInfo, EvtCreateGadgetNotify, EvtDestroyGadgetNotify, EvtDestroyServerGadgetNotify,
    EvtLocalGadgetOwnerLeaveSceneNotify, ForwardType, GadgetBornType, Vector, VisionType,
};
use open_shen_proto::{Command, ENTITY_CLIENT_MARK, client_entity_mark};
use open_shen_resources::{GadgetCombatProperty, LevelOption};
use open_shen_types::{EntityCategory, EntityId, GadgetId, LifeState, SceneId, Uid, Vec3};
use open_shen_world_ability::init_gadget_abilities;
use open_shen_world_combat::{
    CreatureDied, HpOutcome, HpReason, Life, creature_level, init_gadget_props, kill,
};
use open_shen_world_group::group::origin::inherit_origin_owner;
use open_shen_world_scene::aoi::{SpawnRoom, Visibility, VisionLevel};
use open_shen_world_scene::authority::{Authority, AuthorityRule};
use open_shen_world_scene::enter::{Entering, SameScene, ScenePresence};
use open_shen_world_scene::entity::{
    SpawnId, SpawnSpec, Transform, VisionContext, despawn_entities, despawn_entities_except,
    spawn_entities_except,
};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::{InScene, entity_by_id, sort_by_entity_id};
use open_shen_world_scene::invoke::recipients;
use open_shen_world_scene::peer::uid_of_peer;
use open_shen_world_scene::scene::SceneLayouts;
use open_shen_world_scene::team::on_field;
use tracing::{debug, warn};

use crate::ability::kill_self::leave;
use crate::gadget::consts::GadgetType;
use crate::gadget::{Gadget, GadgetStateComp, MISS, StateBeginTime, now_s, vision_level};
use crate::monster::level::dungeon_revise_level;

/// The gadget's owner is `Gadget::owner`, as for server gadgets.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ClientGadget {
    pub creator: Uid,
    pub prop_owner: Option<Entity>,
    pub life: ClientGadgetLife,
    pub echo: ClientGadgetEcho,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientGadgetLife {
    UntilDestroyed,
    ByOwner,
}

/// A copy of the create, only echoed back in `ClientGadgetInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientGadgetEcho {
    pub target: Option<EntityId>,
    pub targets: Vec<EntityId>,
    /// 3.4's `ClientGadgetInfo` had no lock points.
    pub lock_points: Vec<u32>,
    pub camp_id: u32,
    pub camp_type: u32,
    pub async_load: bool,
    pub peer_id_from_player: bool,
}

impl ClientGadgetEcho {
    fn from_create(notify: &EvtCreateGadgetNotify) -> Self {
        let raw = notify.target_entity_id;
        Self {
            target: (raw != 0).then(|| EntityId::from_raw(raw)),
            targets: notify
                .target_entity_id_list
                .iter()
                .map(|raw| EntityId::from_raw(*raw))
                .collect(),
            lock_points: notify.target_lock_point_index_list.clone(),
            camp_id: notify.camp_id,
            camp_type: notify.camp_type,
            async_load: notify.is_async_load,
            peer_id_from_player: notify.is_peer_id_from_player,
        }
    }

    /// Builds the viewers' info, with `guid` never sent back.
    pub(crate) fn info(&self, owner_entity_id: u32) -> ClientGadgetInfo {
        ClientGadgetInfo {
            camp_id: self.camp_id,
            camp_type: self.camp_type,
            owner_entity_id,
            target_entity_id: self.target.map_or(0, EntityId::raw),
            async_load: self.async_load,
            is_peer_id_from_player: self.peer_id_from_player,
            target_entity_id_list: self.targets.iter().map(|id| id.raw()).collect(),
            target_lock_point_index_list: self.lock_points.clone(),
            ..ClientGadgetInfo::default()
        }
    }
}

/// On removal, despawn included, tells the scene the owner left.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(on_remove = owner_left_scene)]
pub(crate) struct LocalGadgetOwner {
    scene: Entity,
    id: EntityId,
}

/// The creator sees it too but gets no appear (`exclude_uid`).
pub(crate) fn on_create(world: &mut World, ctx: &HandlerCtx, notify: EvtCreateGadgetNotify) {
    let Some(request) = checked_request(world, ctx, &notify) else {
        return;
    };

    let (owner, life) = bind_owner_life(world, request.scene, &notify);
    let (entity, spec) = create_client_gadget(world, ctx, &notify, &request, owner, life);

    let meet = VisionContext { kind: VisionType::MEET, param: ctx.uid.0 };
    if let Err(error) = spawn_entities_except(world, vec![(Some(entity), spec)], meet, ctx.uid) {
        world.despawn(entity);
        refuse(ctx.uid, &notify, &error.to_string());
        return;
    }

    forward(world, ctx.uid, notify.forward_type, notify);
}

/// A create request that passed the checks.
struct CreateRequest {
    scene: Entity,
    gadget_id: GadgetId,
    kind: GadgetType,
    level: VisionLevel,
    transform: Transform,
}

/// Refuses a request the client should not have sent, logging why.
fn checked_request(
    world: &World,
    ctx: &HandlerCtx,
    notify: &EvtCreateGadgetNotify,
) -> Option<CreateRequest> {
    let (scene, scene_id) = world
        .get::<ScenePresence>(ctx.player)
        .map(|at| (at.scene, at.scene_id))?;

    let gadget_id = GadgetId(notify.config_id);
    let Some((kind, level)) = gadget_row(world, gadget_id) else {
        refuse(ctx.uid, notify, "names no gadget");
        return None;
    };

    let mark = sender_mark(world.get::<ProtocolVersion>(ctx.player));
    if !carries_client_mark(notify.entity_id, mark) {
        refuse(ctx.uid, notify, "has no client mark");
        return None;
    }

    let transform = Transform {
        pos: vec3(notify.init_pos.as_ref()),
        rot: vec3(notify.init_euler_angles.as_ref()),
    };

    if !is_finite(transform.pos) || !is_finite(transform.rot) {
        refuse(ctx.uid, notify, "is not finite");
        return None;
    }

    if !in_bounds(world, scene_id, transform.pos) {
        refuse(ctx.uid, notify, "is outside the scene");
        return None;
    }

    Some(CreateRequest { scene, gadget_id, kind, level, transform })
}

/// Finds the owner and binds the gadget's lifetime to it.
///
/// A `ByOwner` gadget marks its living owner, or tells the scene a gone one left.
fn bind_owner_life(
    world: &mut World,
    scene: Entity,
    notify: &EvtCreateGadgetNotify,
) -> (Option<Entity>, ClientGadgetLife) {
    let owner = find(world, scene, notify.owner_entity_id);
    let life = if notify.is_true_life_time_by_owner {
        ClientGadgetLife::ByOwner
    } else {
        ClientGadgetLife::UntilDestroyed
    };

    let living_owner = owner.filter(|owner| is_alive(world, *owner));
    if life == ClientGadgetLife::ByOwner {
        let owner_id = EntityId::from_raw(notify.owner_entity_id);
        match living_owner {
            Some(owner) => {
                let marked = LocalGadgetOwner { scene, id: owner_id };
                world.entity_mut(owner).insert(marked);
            }
            None if notify.owner_entity_id != 0 => {
                notify_owner_left(&mut world.resource_mut::<Outbox>(), scene, owner_id);
            }
            None => {}
        }
    }

    (owner, life)
}

/// Creates the entity under the client's own id, with its spawn spec.
fn create_client_gadget(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: &EvtCreateGadgetNotify,
    request: &CreateRequest,
    owner: Option<Entity>,
    life: ClientGadgetLife,
) -> (Entity, SpawnSpec) {
    let CreateRequest { scene, gadget_id, kind, level, transform } = *request;
    let gadget = Gadget {
        gadget_id,
        kind,
        born: GadgetBornType::PLAYER,
        owner,
        mark_flag: 0,
        interact_id: None,
    };

    let client = ClientGadget {
        creator: ctx.uid,
        prop_owner: find(world, scene, notify.prop_owner_entity_id),
        life,
        echo: ClientGadgetEcho::from_create(notify),
    };

    let begin = StateBeginTime(now_s(world));
    let room = SpawnRoom(notify.room_id);
    let entity = world
        .spawn((gadget, GadgetStateComp(0), begin, client, room))
        .id();
    if let Some(owner) = owner {
        inherit_origin_owner(world, entity, owner);
    }

    init_props(world, entity, gadget_id, ctx.player, owner);
    init_gadget_abilities(world, entity, gadget_id);

    // Nobody sees the group of a switched-out owner.
    let grouped_with = owner.filter(|owner| {
        notify.sight_group_with_owner
            && world.get::<Visibility>(*owner) != Some(&Visibility::Hidden)
    });
    let holder = holder_of(world, ctx.uid, owner, notify.is_peer_id_from_player);
    let spec = SpawnSpec {
        scene,
        category: EntityCategory::Gadget,
        transform,
        visibility: sight_visibility(world, grouped_with, level),
        authority: AuthorityRule::Owner(holder),
        id: SpawnId::FromClient(EntityId::from_raw(notify.entity_id)),
    };

    (entity, spec)
}

/// Forwarded even when gone.
///
/// Only its creator despawns it.
pub(crate) fn on_destroy(world: &mut World, ctx: &HandlerCtx, notify: EvtDestroyGadgetNotify) {
    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };

    if let Some(gadget) = find(world, scene, notify.entity_id) {
        let created = world
            .get::<ClientGadget>(gadget)
            .is_some_and(|client| client.creator == ctx.uid);
        if !created {
            debug!(
                "{} destroys gadget {} it did not create, dropped",
                ctx.uid, notify.entity_id
            );
            return;
        }

        despawn_entities_except(world, &[gadget], MISS, ctx.uid);
    }

    forward(world, ctx.uid, notify.forward_type, notify);
}

/// Destroys a client gadget on a server request, with neither creator nor authority checked.
pub(crate) fn on_destroy_server(
    world: &mut World,
    ctx: &HandlerCtx,
    notify: EvtDestroyServerGadgetNotify,
) {
    let Some(scene) = world.get::<ScenePresence>(ctx.player).map(|at| at.scene) else {
        return;
    };

    let Some(gadget) = find(world, scene, notify.entity_id) else {
        debug!(
            "{} destroys entity {}, not found",
            ctx.uid, notify.entity_id
        );
        return;
    };

    if !removable_by_client(world, gadget) {
        debug!(
            "{} destroys entity {}, not a gadget the client can remove, dropped",
            ctx.uid, notify.entity_id
        );
        return;
    }

    // A killed gadget leaves through the death pipeline, after the kill settles.
    let living = world
        .get::<Life>(gadget)
        .is_some_and(|life| life.state == LifeState::Alive);
    let killed = living
        && matches!(
            kill(world, gadget, HpReason::SubKillServerGadget, None),
            HpOutcome::Killed { .. }
        );
    if !killed {
        leave(world, gadget);
    }
}

/// A monster or avatar is no gadget.
fn removable_by_client(world: &World, entity: Entity) -> bool {
    let Some(gadget) = world.get::<Gadget>(entity) else {
        return false;
    };
    let data = &world.resource::<GameData>().0;

    data.gadget()
        .gadgets
        .get(gadget.gadget_id)
        .is_some_and(|row| data.gadget().configs.can_remove_by_client(&row.json_name))
}

/// The destroy-on-leave and destroy-on-disconnect lists.
///
/// A disconnect leaves the scene too.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let created = client_gadgets(world, |_, client| client.creator == left.uid);
    despawn_entities(world, &created, MISS);
}

pub(crate) fn on_owner_died(world: &mut World, died: &CreatureDied) {
    owner_gone(world, died.entity);
}

/// Leaving the scene or the team, on the field or off it.
pub(crate) fn on_avatar_left(world: &mut World, avatar: Entity) {
    owner_gone(world, avatar);
}

/// A `ByOwner` gadget goes with its owner, whose lost mark tells the scene.
fn owner_gone(world: &mut World, owner: Entity) {
    if let Ok(mut owner) = world.get_entity_mut(owner) {
        owner.remove::<LocalGadgetOwner>();
    }
    let owned = client_gadgets(world, |gadget, client| {
        client.life == ClientGadgetLife::ByOwner && gadget.owner == Some(owner)
    });
    despawn_entities(world, &owned, MISS);
}

/// A same-scene teleport tells of each owner in the team, a change of character tells nobody.
///
/// The client kills all it keeps for an owner it hears of, Furina's Salon Members included.
pub(crate) fn on_avatar_hidden(world: &mut World, avatar: Entity) {
    let Some((player, _)) = owner_of(world, avatar) else {
        return;
    };

    let teleports = world
        .get::<Entering>(player)
        .is_some_and(|entering| entering.origin.same_scene() == SameScene::Yes);
    if !teleports {
        return;
    }

    for avatar in on_field(world, player) {
        if let Some(owner) = world.get::<LocalGadgetOwner>(avatar).copied() {
            notify_owner_left(&mut world.resource_mut::<Outbox>(), owner.scene, owner.id);
        }
    }
}

/// Runs from the entity disappear.
fn owner_left_scene(mut world: DeferredWorld, context: HookContext) {
    let Some(owner) = world.get::<LocalGadgetOwner>(context.entity).copied() else {
        return;
    };

    notify_owner_left(&mut world.resource_mut::<Outbox>(), owner.scene, owner.id);
}

fn notify_owner_left(outbox: &mut Outbox, scene: Entity, owner: EntityId) {
    let left = EvtLocalGadgetOwnerLeaveSceneNotify {
        entity_id: owner.raw(),
        ..EvtLocalGadgetOwnerLeaveSceneNotify::default()
    };
    let to = Recipient::Scene { scene, except: None };
    outbox.send(to, left);
}

fn client_gadgets(
    world: &mut World,
    wanted: impl Fn(&Gadget, &ClientGadget) -> bool,
) -> Vec<Entity> {
    let mut query = world.query::<(Entity, &Gadget, &ClientGadget)>();
    let mut found: Vec<Entity> = query
        .iter(world)
        .filter(|(_, gadget, client)| wanted(gadget, client))
        .map(|(entity, _, _)| entity)
        .collect();
    sort_by_entity_id(world, &mut found);

    found
}

fn gadget_row(world: &World, gadget_id: GadgetId) -> Option<(GadgetType, VisionLevel)> {
    let data = &world.resource::<GameData>().0;
    let row = data.gadget().gadgets.get(gadget_id)?;

    Some((
        GadgetType::from_name(&row.gadget_type),
        vision_level(world, &row.vision_level),
    ))
}

/// Picks the gadget's level, where `creator_level` exists only with an owner.
fn client_gadget_level(
    property: Option<&GadgetCombatProperty>,
    creator_level: Option<u32>,
    world_level: Option<u32>,
    dungeon_level: Option<u32>,
) -> u32 {
    let Some(property) = property else {
        return 1;
    };
    let level = match property.level_option {
        LevelOption::Creator => creator_level.unwrap_or(property.level),
        LevelOption::WorldLevel => world_level.unwrap_or(property.level),
        LevelOption::DungeonLevel => dungeon_level.unwrap_or(property.level),
        LevelOption::None => property.level,
    };

    level.max(1)
}

/// An owner already in a group shares that group, not its own.
pub(crate) fn sight_visibility(
    world: &World,
    owner: Option<Entity>,
    level: VisionLevel,
) -> Visibility {
    let Some(owner) = owner else {
        return Visibility::Range(level);
    };
    match world.get::<Visibility>(owner) {
        Some(Visibility::WithOwner(root)) => Visibility::WithOwner(*root),
        _ => Visibility::WithOwner(owner),
    }
}

/// The sender, or a non-avatar owner's holder (0 if none).
fn holder_of(world: &World, sender: Uid, owner: Option<Entity>, peer_from_player: bool) -> Uid {
    let Some(owner) = owner.filter(|_| !peer_from_player) else {
        return sender;
    };

    let category = world.get::<InScene>(owner).and_then(|at| at.id.category());
    if category == Some(EntityCategory::Avatar) {
        return sender;
    }

    world
        .get::<Authority>(owner)
        .and_then(|held| uid_of_peer(world, held.0))
        .unwrap_or(sender)
}

/// Sets the gadget's props at the sender's level, owned by the prop owner, else the owner.
fn init_props(
    world: &mut World,
    gadget: Entity,
    gadget_id: GadgetId,
    sender: Entity,
    owner: Option<Entity>,
) {
    let data = world.resource::<GameData>().0.clone();
    let Some(row) = data.gadget().gadgets.get(gadget_id) else {
        return;
    };

    let property = data.gadget().configs.property(&row.json_name);
    let creator_level = owner.map(|owner| creature_level(world, owner).unwrap_or(1));
    let world_level = world.get::<WorldLevel>(sender).map(|level| level.0);
    let dungeon_level = world
        .get::<ScenePresence>(sender)
        .and_then(|at| dungeon_revise_level(world, at.scene));
    let level = client_gadget_level(property, creator_level, world_level, dungeon_level);

    let prop_owner = world
        .get::<ClientGadget>(gadget)
        .and_then(|client| client.prop_owner);
    init_gadget_props(world, gadget, row, level, prop_owner.or(owner));
}

/// The sender's version mark.
///
/// The common one when the gate named no version this manifest has.
fn sender_mark(version: Option<&ProtocolVersion>) -> u32 {
    version
        .and_then(|version| client_entity_mark(&version.0))
        .unwrap_or(ENTITY_CLIENT_MARK)
}

/// An id whose peer is 0 is refused.
///
/// While no mark is recovered (0) any id passes.
fn carries_client_mark(raw_id: u32, mark: u32) -> bool {
    mark == 0 || EntityId::from_raw(raw_id).is_client_allocated(mark)
}

/// Finds a switched-out avatar too, whose summons go on creating gadgets.
fn find(world: &World, scene: Entity, raw_id: u32) -> Option<Entity> {
    if raw_id == 0 {
        return None;
    }

    entity_by_id(world, scene, EntityId::from_raw(raw_id))
}

/// A creature without HP counts as alive.
fn is_alive(world: &World, entity: Entity) -> bool {
    world
        .get::<Life>(entity)
        .is_none_or(|life| life.state == LifeState::Alive)
}

/// A scene without a script has no bounds.
pub(crate) fn in_bounds(world: &World, scene_id: SceneId, pos: Vec3) -> bool {
    world
        .resource::<SceneLayouts>()
        .0
        .get(&scene_id)
        .is_none_or(|layout| layout.contains(pos))
}

fn vec3(vector: Option<&Vector>) -> Vec3 {
    vector.map_or(Vec3::ZERO, from_vector)
}

fn is_finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Over the sender's scene.
///
/// `ONLY_SERVER` reaches nobody.
fn forward<M: Command>(world: &mut World, sender: Uid, forward: ForwardType, msg: M) {
    let receivers = recipients(world, sender, None, forward, &[]);
    if !receivers.is_empty() {
        send(world, Recipient::Players(receivers), msg);
    }
}

fn refuse(uid: Uid, notify: &EvtCreateGadgetNotify, why: &str) {
    static REFUSED: AtomicU32 = AtomicU32::new(0);
    let count = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if count == 1 || count.is_power_of_two() {
        warn!(
            "client gadget {} (config {}) from {uid} {why}, dropped ({count} so far)",
            notify.entity_id, notify.config_id
        );
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::ENTITY_MAX_INDEX;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::combat_invoke_entry::CombatData;
    use open_shen_proto::game::{
        AbilityIdentifier, AbilityInvocationsNotify, AbilityInvokeEntry, AbilityInvokeEntryHead,
        AbilityMetaModifierChange, AbilityString, AttackResult, CombatInvocationsNotify,
        CombatInvokeEntry, EntityMoveInfo, EvtBeingHitInfo, EvtLocalGadgetOwnerLeaveSceneNotify,
        ForwardType, LifeStateChangeNotify, MotionInfo, MotionState, SceneEntityAppearNotify,
        SceneEntityDisappearNotify, Vector, ability_string, scene_entity_info, scene_gadget_info,
    };
    use open_shen_resources::{
        AbilityConfigs, ActionKind, ActionParams, ActionTarget, AttackInfo, ConfigAbility,
        ConfigAction, ConfigModifier, ConfigTypeName, LocalId, ResourcePack, Site, Sites,
    };
    use open_shen_types::{
        AbilityHash, AvatarId, ConfigId, ElementType, EntityId, Guid, PeerId, Vec3,
    };
    use open_shen_world_ability::{DEFAULT_OVERRIDE, Origin, add_ability};
    use open_shen_world_combat::{
        AcceptedHit, CombatLimits, CreatureLevel, FightProps, HitVerdict, ReactionType,
        WatchedReaction, validate_hit,
    };
    use open_shen_world_scene::aoi::{reset_view, room_of, viewers_of};
    use open_shen_world_scene::authority::force_authority;
    use open_shen_world_scene::enter::{TransferDest, TransferReason, begin_transfer};
    use open_shen_world_scene::entity::{Transform, hide_avatar};
    use open_shen_world_scene::ids::{SCENE_ENTITY_ID, entity_by_id};
    use open_shen_world_scene::invoke::InvokeCtx;
    use open_shen_world_scene::peer::peer_of;

    use super::*;
    use crate::gadget::Gadget;
    use crate::testing::{BIG_WORLD, CRATE, GUEST, HILI, Harness, OWNER, PLAIN, REMOVABLE};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);
    /// A 7.2 arrow's id as the client sends it: category 4 under the client's top bit.
    const ARROW: u32 = 0xA030_0444;
    const REPLACE: VisionContext = VisionContext { kind: VisionType::REPLACE, param: 0 };

    struct Field {
        harness: Harness,
        scene: Entity,
        monster: Entity,
        avatar: Entity,
    }

    fn field() -> Field {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let monster = harness.monster(group, 1).unwrap();
        harness.give_hp(avatar, 100.0);
        harness.sent_kinds();

        Field { harness, scene, monster, avatar }
    }

    impl Field {
        /// The hilichurl's arrow at the avatar, as the 7.2 client announces one.
        fn arrow(&self, entity_id: u32) -> EvtCreateGadgetNotify {
            let monster = self.harness.entity_id(self.monster).raw();
            EvtCreateGadgetNotify {
                init_pos: Some(Vector { x: 150.0, y: 1.5, z: 152.0, ..Vector::default() }),
                init_euler_angles: Some(Vector { y: 262.0, ..Vector::default() }),
                owner_entity_id: monster,
                prop_owner_entity_id: monster,
                config_id: PLAIN.0,
                entity_id,
                forward_type: ForwardType::ONLY_SERVER,
                target_entity_id: self.harness.entity_id(self.avatar).raw(),
                ..EvtCreateGadgetNotify::default()
            }
        }

        /// The owner ids each `EvtLocalGadgetOwnerLeaveSceneNotify` sent to the scene names.
        fn owner_left(&mut self) -> Vec<u32> {
            let scene = Recipient::Scene { scene: self.scene, except: None };
            let sent = self.harness.sent::<EvtLocalGadgetOwnerLeaveSceneNotify>();
            assert!(sent.iter().all(|(to, _)| *to == scene));

            sent.into_iter().map(|(_, left)| left.entity_id).collect()
        }

        /// The avatar's id once a by-owner arrow names it as owner.
        fn avatar_owned_arrow(&mut self) -> u32 {
            let marker = Avatar { avatar_id: open_shen_types::AvatarId(10000007) };
            self.harness.world.entity_mut(self.avatar).insert(marker);
            let avatar = self.harness.entity_id(self.avatar).raw();
            let mut by_owner = self.arrow(ARROW);
            by_owner.is_true_life_time_by_owner = true;
            by_owner.owner_entity_id = avatar;
            by_owner.prop_owner_entity_id = avatar;
            self.harness.notify(OWNER, by_owner);

            avatar
        }

        fn hide_avatar(&mut self) {
            hide_avatar(&mut self.harness.world, self.avatar, REPLACE);
            self.harness.settle();
        }

        /// `entity_id`'s arrow from a sender on `version`.
        ///
        /// The spawned gadget, if any.
        fn sent_by(&mut self, version: &str, entity_id: u32) -> Option<Entity> {
            let owner = self.harness.player(OWNER);
            let version = ProtocolVersion(version.to_owned());
            self.harness.world.entity_mut(owner).insert(version);
            self.harness.notify(OWNER, self.arrow(entity_id));

            self.gadget(entity_id)
        }

        fn gadget(&self, entity_id: u32) -> Option<Entity> {
            entity_by_id(
                &self.harness.world,
                self.scene,
                EntityId::from_raw(entity_id),
            )
        }

        fn hit(&mut self, attacker_id: u32, damage: f32) {
            let attack = AttackResult {
                attacker_id,
                defense_id: self.harness.entity_id(self.avatar).raw(),
                damage,
                ..AttackResult::default()
            };
            let entry = CombatInvokeEntry {
                combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
                    attack_result: Some(attack),
                    ..EvtBeingHitInfo::default()
                }),
                forward_type: ForwardType::TO_ALL,
                ..CombatInvokeEntry::default()
            };
            let hits = CombatInvocationsNotify {
                invoke_list: vec![entry],
                ..CombatInvocationsNotify::default()
            };
            self.harness.notify(OWNER, hits);
        }
    }

    #[test]
    fn a_client_gadget_keeps_the_clients_entity_id() {
        let mut field = field();

        field.harness.notify(OWNER, field.arrow(ARROW));

        let arrow = field.gadget(ARROW).expect("the arrow is in the scene");
        let world = &field.harness.world;
        let gadget = world.get::<Gadget>(arrow).unwrap();
        assert_eq!(
            (gadget.gadget_id, gadget.owner),
            (PLAIN, Some(field.monster))
        );
        assert_eq!(
            world.get::<ClientGadget>(arrow),
            Some(&ClientGadget {
                creator: OWNER,
                prop_owner: Some(field.monster),
                life: ClientGadgetLife::UntilDestroyed,
                echo: ClientGadgetEcho {
                    target: Some(field.harness.entity_id(field.avatar)),
                    ..ClientGadgetEcho::default()
                },
            })
        );
        assert!(field.harness.sent::<SceneEntityAppearNotify>().is_empty());
        assert!(field.harness.sent::<EvtCreateGadgetNotify>().is_empty());
    }

    #[test]
    fn a_force_clean_members_client_gadget_is_its_sub_entity() {
        use open_shen_world_group::group::Group;
        use open_shen_world_group::group::origin::{OriginOwner, del_sub_entities};

        let mut field = field();
        let group = field.harness.group(field.scene, 7).unwrap();
        let mut held = field.harness.world.get_mut::<Group>(group).unwrap();
        held.entry.force_clean_sub_entity = true;

        field.harness.notify(OWNER, field.arrow(ARROW));

        let arrow = field.gadget(ARROW).expect("the arrow is in the scene");
        let origin = OriginOwner { group, config_id: ConfigId(1) };
        assert_eq!(field.harness.world.get::<OriginOwner>(arrow), Some(&origin));
        del_sub_entities(&mut field.harness.world, group, ConfigId(1));
        assert_eq!(field.gadget(ARROW), None);
        assert!(field.harness.world.get_entity(field.monster).is_ok());
    }

    #[test]
    fn a_client_gadget_appears_to_every_viewer_but_its_creator() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.sent_kinds();
        let mut arrow = field.arrow(ARROW);
        arrow.is_peer_id_from_player = true;

        field.harness.notify(OWNER, arrow);

        let appeared = field.harness.sent::<SceneEntityAppearNotify>();
        assert_eq!(appeared.len(), 1);
        assert_eq!(appeared[0].0, Recipient::Player(GUEST));
        let info = &appeared[0].1.entity_list[0];
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &info.entity else {
            panic!("the arrow appears as no gadget: {info:?}");
        };

        let client = ClientGadgetInfo {
            owner_entity_id: field.harness.entity_id(field.monster).raw(),
            target_entity_id: field.harness.entity_id(field.avatar).raw(),
            is_peer_id_from_player: true,
            ..ClientGadgetInfo::default()
        };

        assert_eq!(
            (info.entity_id, gadget.content.clone()),
            (
                ARROW,
                Some(scene_gadget_info::Content::ClientGadget(client))
            )
        );
        let arrow = field.gadget(ARROW).unwrap();
        assert_eq!(viewers_of(&field.harness.world, arrow), [OWNER, GUEST]);
    }

    #[test]
    fn a_client_gadgets_appear_echoes_the_creates_camp_and_targets() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.sent_kinds();
        let (avatar, monster) = (
            field.harness.entity_id(field.avatar).raw(),
            field.harness.entity_id(field.monster).raw(),
        );
        let mut camped = field.arrow(ARROW);
        camped.target_entity_id_list = vec![avatar, monster];
        camped.camp_id = 1001;
        camped.camp_type = 2;
        camped.is_async_load = true;
        camped.is_peer_id_from_player = true;
        camped.guid = 3;

        field.harness.notify(OWNER, camped);

        let appeared = field.harness.sent::<SceneEntityAppearNotify>();
        let info = &appeared[0].1.entity_list[0];
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &info.entity else {
            panic!("the arrow appears as no gadget: {info:?}");
        };

        let client = ClientGadgetInfo {
            camp_id: 1001,
            camp_type: 2,
            owner_entity_id: monster,
            target_entity_id: avatar,
            async_load: true,
            is_peer_id_from_player: true,
            target_entity_id_list: vec![avatar, monster],
            ..ClientGadgetInfo::default()
        };

        assert_eq!(
            gadget.content,
            Some(scene_gadget_info::Content::ClientGadget(client))
        );
    }

    #[test]
    fn a_late_guest_sees_the_creates_lock_points_in_the_appear() {
        let mut field = field();
        let mut aimed = field.arrow(ARROW);
        aimed.target_lock_point_index_list = vec![1, 3];

        field.harness.notify(OWNER, aimed);
        field.harness.add_guest();
        field.harness.sent_kinds();

        field.harness.enter(GUEST, field.scene, AT);

        let appeared = field.harness.sent::<SceneEntityAppearNotify>();
        let arrow = appeared
            .iter()
            .filter(|(to, _)| *to == Recipient::Player(GUEST))
            .flat_map(|(_, notify)| &notify.entity_list)
            .find(|info| info.entity_id == ARROW)
            .expect("the guest sees the arrow appear");
        let Some(scene_entity_info::Entity::Gadget(gadget)) = &arrow.entity else {
            panic!("the arrow appears as no gadget: {arrow:?}");
        };

        let Some(scene_gadget_info::Content::ClientGadget(client)) = &gadget.content else {
            panic!("the arrow appears as no client gadget: {gadget:?}");
        };

        assert_eq!(client.target_lock_point_index_list, [1, 3]);
    }

    #[test]
    fn entries_about_a_client_gadget_to_all_reach_its_creator_too() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.notify(OWNER, field.arrow(ARROW));
        field.harness.sent_kinds();
        let flight = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: ARROW,
                motion_info: Some(MotionInfo {
                    pos: Some(Vector { x: 151.0, z: 151.0, ..Vector::default() }),
                    state: MotionState::RUN,
                    ..MotionInfo::default()
                }),
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL,
            ..CombatInvokeEntry::default()
        };

        let ability = AbilityInvokeEntry {
            entity_id: ARROW,
            forward_type: ForwardType::TO_ALL,
            ..AbilityInvokeEntry::default()
        };

        let moves = CombatInvocationsNotify {
            invoke_list: vec![flight],
            ..CombatInvocationsNotify::default()
        };

        field.harness.notify(OWNER, moves);
        let abilities = AbilityInvocationsNotify {
            invokes: vec![ability],
            ..AbilityInvocationsNotify::default()
        };

        field.harness.notify(OWNER, abilities);

        let reached = |to: &Recipient| match to {
            Recipient::Players(uids) => uids.clone(),
            Recipient::Player(uid) => vec![*uid],
            other => panic!("sent to {other:?}"),
        };

        let combat = field.harness.sent::<CombatInvocationsNotify>();
        assert_eq!(reached(&combat[0].0), [OWNER, GUEST]);
        let mut ability = field.harness.sent::<AbilityInvocationsNotify>();
        ability.sort_by_key(|(to, _)| reached(to));
        let ability: Vec<Uid> = ability.iter().flat_map(|(to, _)| reached(to)).collect();
        assert_eq!(ability, [OWNER, GUEST]);
    }

    #[test]
    fn a_client_gadgets_move_and_despawn_reach_its_creators_partner() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.notify(OWNER, field.arrow(ARROW));
        field.harness.sent_kinds();
        let motion = MotionInfo {
            pos: Some(Vector { x: 151.0, z: 151.0, ..Vector::default() }),
            state: MotionState::RUN,
            ..MotionInfo::default()
        };

        let flight = CombatInvokeEntry {
            combat_data: CombatData::EntityMove(EntityMoveInfo {
                entity_id: ARROW,
                motion_info: Some(motion),
                ..EntityMoveInfo::default()
            }),
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..CombatInvokeEntry::default()
        };

        let moves = CombatInvocationsNotify {
            invoke_list: vec![flight],
            ..CombatInvocationsNotify::default()
        };

        field.harness.notify(OWNER, moves);
        let forwarded = field.harness.sent::<CombatInvocationsNotify>();
        assert_eq!(forwarded.len(), 1);
        assert_eq!(forwarded[0].0, Recipient::Players(vec![GUEST]));

        let owner = field.harness.player(OWNER);
        reset_view(&mut field.harness.world, owner);
        let missed = field.harness.sent::<SceneEntityDisappearNotify>();
        assert!(missed.iter().all(|(to, _)| *to == Recipient::Player(OWNER)));
        let left = LeftScene { uid: OWNER, scene_id: BIG_WORLD };
        emit(&mut field.harness.world, left);
        field.harness.settle();
        let gone = field.harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(
            (&gone[0].0, gone[0].1.entity_list.as_slice()),
            (&Recipient::Player(GUEST), &[ARROW][..])
        );
    }

    #[test]
    fn an_id_must_carry_the_client_mark_once_one_is_recovered() {
        let marked = EntityId::new(EntityCategory::Gadget, 0x30_0444)
            .unwrap()
            .raw();
        let peer_two = EntityId::new(EntityCategory::Gadget, 0x50_0444)
            .unwrap()
            .raw();
        let unmarked = EntityId::new(EntityCategory::Gadget, 0x444).unwrap().raw();

        assert!(carries_client_mark(unmarked, 0));
        assert!(carries_client_mark(marked, 0x7E0_0000));
        assert!(carries_client_mark(peer_two, 0x7E0_0000));
        assert!(!carries_client_mark(unmarked, 0x7E0_0000));
    }

    #[test]
    fn every_7_2_peer_id_carries_the_client_mark_and_no_server_id_does() {
        for peer in 1..=63 {
            let arrow = 20 << 27 | peer << 21 | 0x10_0000 | 0x444;
            assert!(carries_client_mark(arrow, ENTITY_CLIENT_MARK), "{arrow:#x}");
        }

        for index in [1, ENTITY_MAX_INDEX] {
            let server = EntityId::new(EntityCategory::Gadget, index).unwrap().raw();
            assert!(
                !carries_client_mark(server, ENTITY_CLIENT_MARK),
                "{index:#x}"
            );
        }
    }

    #[test]
    fn each_sender_version_has_its_own_client_mark() {
        let named = |name: &str| sender_mark(Some(&ProtocolVersion(name.to_owned())));
        assert_eq!(named("v72"), 0x7E0_0000);
        for name in ["v65", "v66", "v70"] {
            assert_eq!(named(name), 0, "{name}");
        }

        assert_eq!(named("v71"), ENTITY_CLIENT_MARK);
        assert_eq!(named(""), ENTITY_CLIENT_MARK);
        assert_eq!(sender_mark(None), ENTITY_CLIENT_MARK);
    }

    #[test]
    fn a_peerless_id_is_judged_by_its_senders_version() {
        let peerless = EntityId::new(EntityCategory::Gadget, 0x444).unwrap().raw();
        assert_eq!(field().sent_by("v72", peerless), None);
        assert!(field().sent_by("v70", peerless).is_some());
    }

    #[test]
    fn a_7_2_marked_id_is_accepted_from_either_version() {
        for version in ["v72", "v70"] {
            assert!(field().sent_by(version, ARROW).is_some(), "{version}");
        }
    }

    #[test]
    fn a_client_gadget_is_held_by_its_monster_owners_holder_unless_the_sender_claims_it() {
        let mut field = field();
        field.harness.add_guest();
        let guest_avatar = field.harness.enter(GUEST, field.scene, AT);
        let world = &mut field.harness.world;
        let sender_peer = peer_of(world, OWNER).unwrap();
        let guest_peer = peer_of(world, GUEST).unwrap();
        force_authority(world, field.monster, guest_peer);

        field.harness.notify(OWNER, field.arrow(ARROW));
        let mut claimed = field.arrow(ARROW + 1);
        claimed.is_peer_id_from_player = true;
        field.harness.notify(OWNER, claimed);
        let mut avatar_owned = field.arrow(ARROW + 2);
        avatar_owned.owner_entity_id = field.harness.entity_id(guest_avatar).raw();
        field.harness.notify(OWNER, avatar_owned);

        let held = |id| {
            let gadget = field.gadget(id).unwrap();
            field.harness.world.get::<Authority>(gadget).copied()
        };

        assert_eq!(held(ARROW), Some(Authority(guest_peer)));
        assert_eq!(held(ARROW + 1), Some(Authority(sender_peer)));
        assert_eq!(held(ARROW + 2), Some(Authority(sender_peer)));
    }

    #[test]
    fn a_hit_from_a_client_gadget_answers_for_its_monster_owner() {
        let mut field = field();
        field.harness.notify(OWNER, field.arrow(ARROW));
        let arrow = field.gadget(ARROW).unwrap();
        let ctx = InvokeCtx {
            uid: OWNER,
            player: field.harness.player(OWNER),
            scene: field.scene,
            peer: PeerId(1),
        };

        let attack = AttackResult {
            attacker_id: ARROW,
            defense_id: field.harness.entity_id(field.avatar).raw(),
            damage: 30.0,
            ..AttackResult::default()
        };

        let verdict = validate_hit(
            &field.harness.world,
            &ctx,
            &attack,
            &CombatLimits::default(),
        );

        let HitVerdict::Apply(AcceptedHit { attacker, reason, .. }) = verdict else {
            panic!("the arrow's hit is refused: {verdict:?}");
        };

        assert_eq!((attacker, reason), (Some(arrow), HpReason::SubMonster));
    }

    #[test]
    fn a_hit_from_an_avatars_client_gadget_credits_its_player() {
        let mut field = field();
        let mut skill = field.arrow(ARROW);
        skill.owner_entity_id = field.harness.entity_id(field.avatar).raw();
        skill.prop_owner_entity_id = skill.owner_entity_id;
        field.harness.notify(OWNER, skill);
        field.harness.give_hp(field.monster, 100.0);
        let ctx = InvokeCtx {
            uid: OWNER,
            player: field.harness.player(OWNER),
            scene: field.scene,
            peer: PeerId(1),
        };

        let attack = AttackResult {
            attacker_id: ARROW,
            defense_id: field.harness.entity_id(field.monster).raw(),
            damage: 30.0,
            ..AttackResult::default()
        };

        let verdict = validate_hit(
            &field.harness.world,
            &ctx,
            &attack,
            &CombatLimits::default(),
        );

        let HitVerdict::Apply(accepted) = verdict else {
            panic!("the skill gadget's hit is refused: {verdict:?}");
        };

        assert_eq!(
            (accepted.attacker_uid, accepted.reason),
            (Some(OWNER), HpReason::SubAvatar)
        );
    }

    #[test]
    fn a_hilichurl_arrow_takes_the_avatars_hp() {
        let mut field = field();
        field.harness.notify(OWNER, field.arrow(ARROW));

        field.hit(ARROW, 30.0);

        let hp = field
            .harness
            .world
            .get::<FightProps>(field.avatar)
            .unwrap()
            .cur_hp();
        assert_eq!(hp, 70.0);
    }

    #[test]
    fn a_bad_client_gadget_is_dropped() {
        let mut field = field();
        let mut outside = field.arrow(ARROW);
        outside.init_pos = Some(Vector { x: -10.0, ..Vector::default() });
        let mut unknown = field.arrow(ARROW);
        unknown.config_id = 1;
        let mut not_finite = field.arrow(ARROW);
        not_finite.init_euler_angles = Some(Vector { y: f32::NAN, ..Vector::default() });

        for bad in [outside, unknown, not_finite] {
            field.harness.notify(OWNER, bad);
        }

        assert_eq!(field.gadget(ARROW), None);

        field.harness.notify(OWNER, field.arrow(ARROW));
        let first = field.gadget(ARROW).unwrap();
        let mut again = field.arrow(ARROW);
        again.init_pos = None;
        field.harness.notify(OWNER, again);
        assert_eq!(field.gadget(ARROW), Some(first));
        assert_eq!(
            field.harness.world.get::<Transform>(first).unwrap().pos,
            Vec3::new(150.0, 1.5, 152.0)
        );
    }

    #[test]
    fn only_the_creator_can_destroy_a_client_gadget() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.notify(OWNER, field.arrow(ARROW));
        field.harness.sent_kinds();
        let destroy = EvtDestroyGadgetNotify {
            entity_id: ARROW,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtDestroyGadgetNotify::default()
        };

        field.harness.notify(GUEST, destroy.clone());
        assert!(field.gadget(ARROW).is_some());
        assert!(field.harness.sent::<EvtDestroyGadgetNotify>().is_empty());

        field.harness.notify(OWNER, destroy.clone());
        assert_eq!(field.gadget(ARROW), None);
        assert_eq!(
            field.harness.sent::<EvtDestroyGadgetNotify>(),
            [(Recipient::Players(vec![GUEST]), destroy)]
        );
        let gone = field.harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(
            gone.iter().map(|(to, _)| to).collect::<Vec<_>>(),
            [&Recipient::Player(GUEST)]
        );
    }

    #[test]
    fn a_destroy_for_a_gadget_already_gone_is_still_forwarded() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        field.harness.notify(OWNER, by_owner);
        field.harness.give_hp(field.monster, 100.0);
        kill(
            &mut field.harness.world,
            field.monster,
            HpReason::SubGm,
            None,
        );
        field.harness.settle();
        field.harness.sent_kinds();
        let destroy = EvtDestroyGadgetNotify {
            entity_id: ARROW,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..EvtDestroyGadgetNotify::default()
        };

        field.harness.notify(OWNER, destroy.clone());

        assert_eq!(
            field.harness.sent::<EvtDestroyGadgetNotify>(),
            [(Recipient::Players(vec![GUEST]), destroy)]
        );
    }

    /// Group 7's crate (1), its HP-less removable gadget (2), a plain gadget (3) and a monster (4).
    fn server_gadgets() -> (Harness, Entity) {
        let source = format!(
            "gadgets = {{ \
               {{ config_id = 1, gadget_id = {CRATE}, pos = {{ x = 150, y = 0, z = 150 }}, \
                 level = 1 }}, \
               {{ config_id = 2, gadget_id = {REMOVABLE}, pos = {{ x = 151, y = 0, z = 150 }}, \
                 level = 1 }}, \
               {{ config_id = 3, gadget_id = {PLAIN}, pos = {{ x = 152, y = 0, z = 150 }}, \
                 level = 1 }} }}\n\
             monsters = {{ {{ config_id = 4, monster_id = {HILI}, \
               pos = {{ x = 153, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1, 2, 3 }}, monsters = {{ 4 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::new(&[(7, AT, source.as_str())]);
        let scene = harness.big_world();
        harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        harness.sent_kinds();

        (harness, group)
    }

    fn destroy_server(harness: &mut Harness, entity: Entity) {
        let notify = EvtDestroyServerGadgetNotify {
            entity_id: harness.entity_id(entity).raw(),
            ..EvtDestroyServerGadgetNotify::default()
        };
        harness.notify(OWNER, notify);
    }

    #[test]
    fn a_removable_gadget_the_client_destroys_dies_then_leaves() {
        let (mut harness, group) = server_gadgets();
        let crate_gadget = harness.gadget(group, 1).unwrap();
        let id = harness.entity_id(crate_gadget);

        destroy_server(&mut harness, crate_gadget);

        assert_eq!(harness.gadget(group, 1), None);
        let died = harness.sent::<LifeStateChangeNotify>();
        assert_eq!(died.len(), 1);
        assert_eq!(died[0].1.entity_id, id.raw());
        assert_eq!(died[0].1.life_state, LifeState::Dead.code());
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
        let reasons: Vec<_> = harness
            .events::<CreatureDied>()
            .iter()
            .map(|died| died.reason)
            .collect();
        assert_eq!(reasons, [HpReason::SubKillServerGadget]);
    }

    #[test]
    fn a_removable_gadget_without_hp_leaves_with_die() {
        let (mut harness, group) = server_gadgets();
        let removable = harness.gadget(group, 2).unwrap();
        let id = harness.entity_id(removable);

        destroy_server(&mut harness, removable);

        assert_eq!(harness.gadget(group, 2), None);
        let gone = harness.sent::<SceneEntityDisappearNotify>();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].1.entity_list, [id.raw()]);
        assert_eq!(gone[0].1.disappear_type, VisionType::DIE);
        assert!(harness.events::<CreatureDied>().is_empty());
    }

    #[test]
    fn a_gadget_the_config_keeps_or_a_monster_is_not_destroyed_by_the_client() {
        let (mut harness, group) = server_gadgets();
        let plain = harness.gadget(group, 3).unwrap();
        let monster = harness.monster(group, 4).unwrap();

        destroy_server(&mut harness, plain);
        destroy_server(&mut harness, monster);

        assert_eq!(harness.gadget(group, 3), Some(plain));
        assert_eq!(harness.monster(group, 4), Some(monster));
        assert!(harness.sent_kinds().is_empty());
    }

    #[test]
    fn leaving_the_scene_destroys_the_players_client_gadgets() {
        let mut field = field();
        field.harness.notify(OWNER, field.arrow(ARROW));

        let left = LeftScene { uid: OWNER, scene_id: BIG_WORLD };
        emit(&mut field.harness.world, left);
        field.harness.settle();

        assert_eq!(field.gadget(ARROW), None);
    }

    #[test]
    fn a_by_owner_client_gadget_dies_with_its_owner() {
        let mut field = field();
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        field.harness.notify(OWNER, by_owner);
        field.harness.notify(OWNER, field.arrow(ARROW + 1));
        field.harness.give_hp(field.monster, 100.0);
        let monster = field.harness.entity_id(field.monster).raw();

        kill(
            &mut field.harness.world,
            field.monster,
            HpReason::SubGm,
            None,
        );
        field.harness.settle();

        assert_eq!(field.gadget(ARROW), None);
        assert!(field.gadget(ARROW + 1).is_some());
        assert_eq!(field.owner_left(), [monster]);
        let gone: Vec<Recipient> = field
            .harness
            .sent::<SceneEntityDisappearNotify>()
            .into_iter()
            .filter(|(_, notify)| notify.entity_list.contains(&ARROW))
            .map(|(to, _)| to)
            .collect();
        assert_eq!(gone, [Recipient::Player(OWNER)]);
    }

    #[test]
    fn an_avatar_owner_leaving_the_scene_tells_the_scene_once() {
        let mut field = field();
        let marker = Avatar { avatar_id: open_shen_types::AvatarId(10000007) };
        field.harness.world.entity_mut(field.avatar).insert(marker);
        let avatar = field.harness.entity_id(field.avatar).raw();
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        by_owner.owner_entity_id = avatar;
        by_owner.prop_owner_entity_id = avatar;
        field.harness.notify(OWNER, by_owner);

        despawn_entities(&mut field.harness.world, &[field.avatar], MISS);
        field.harness.settle();
        assert!(field.harness.world.get_entity(field.avatar).is_ok());
        assert_eq!(field.owner_left(), [avatar]);

        field.harness.world.despawn(field.avatar);
        field.harness.settle();
        assert!(field.owner_left().is_empty());
    }

    #[test]
    fn a_change_of_character_tells_nobody_and_keeps_its_summons() {
        let mut field = field();
        field.avatar_owned_arrow();

        field.hide_avatar();
        let kept = field.gadget(ARROW);
        let told = field.owner_left();
        let destroy = EvtDestroyGadgetNotify {
            entity_id: ARROW,
            forward_type: ForwardType::ONLY_SERVER,
            ..EvtDestroyGadgetNotify::default()
        };
        field.harness.notify(OWNER, destroy);

        assert!(kept.is_some());
        assert!(told.is_empty());
        assert_eq!(field.gadget(ARROW), None);
    }

    #[test]
    fn an_owner_leaving_the_team_from_off_the_field_takes_its_summons() {
        let mut field = field();
        let avatar = field.avatar_owned_arrow();
        field.harness.notify(OWNER, field.arrow(ARROW + 1));
        field.hide_avatar();

        despawn_entities(&mut field.harness.world, &[field.avatar], REPLACE);
        field.harness.settle();

        assert_eq!(field.owner_left(), [avatar]);
        assert_eq!(field.gadget(ARROW), None);
        assert!(field.gadget(ARROW + 1).is_some());
    }

    #[test]
    fn an_owner_dying_off_the_field_takes_its_summons() {
        let mut field = field();
        let avatar = field.avatar_owned_arrow();
        field.hide_avatar();

        kill(
            &mut field.harness.world,
            field.avatar,
            HpReason::SubGm,
            None,
        );
        field.harness.settle();

        assert_eq!(field.owner_left(), [avatar]);
        assert_eq!(field.gadget(ARROW), None);
    }

    #[test]
    fn a_same_scene_teleport_tells_the_scene_of_each_owner_in_the_team() {
        let mut field = field();
        let owner = field.avatar_owned_arrow();
        field.hide_avatar();
        let player = field.harness.player(OWNER);
        let dest = TransferDest::Pos { scene_id: BIG_WORLD, pos: AT, rot: None };
        let world = &mut field.harness.world;
        begin_transfer(world, player, dest, TransferReason::Gm).unwrap();

        let current = spawn_object(world, player, Guid::new(OWNER, 2)).unwrap();
        hide_avatar(world, current, MISS);
        field.harness.settle();

        assert_eq!(field.owner_left(), [owner]);
    }

    #[test]
    fn a_switched_out_avatar_owns_what_its_summons_create() {
        let mut field = field();
        let avatar = field.harness.entity_id(field.avatar).raw();
        field.hide_avatar();
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        by_owner.sight_group_with_owner = true;
        by_owner.owner_entity_id = avatar;
        by_owner.prop_owner_entity_id = avatar;

        field.harness.notify(OWNER, by_owner);

        let arrow = field.gadget(ARROW).expect("the arrow is in the scene");
        let owner = Some(field.avatar);
        let world = &field.harness.world;
        assert_eq!(world.get::<Gadget>(arrow).unwrap().owner, owner);
        assert_eq!(world.get::<ClientGadget>(arrow).unwrap().prop_owner, owner);
        assert!(matches!(
            world.get::<Visibility>(arrow),
            Some(Visibility::Range(_))
        ));
        assert!(field.owner_left().is_empty());
    }

    #[test]
    fn a_by_owner_gadgets_owner_leaving_the_scene_tells_the_scene_once() {
        let mut field = field();
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        field.harness.notify(OWNER, by_owner.clone());
        by_owner.entity_id = ARROW + 1;
        field.harness.notify(OWNER, by_owner);
        let monster = field.harness.entity_id(field.monster).raw();

        despawn_entities(&mut field.harness.world, &[field.monster], MISS);
        field.harness.settle();

        assert_eq!(field.owner_left(), [monster]);
    }

    #[test]
    fn an_owner_of_only_until_destroyed_gadgets_leaves_silently() {
        let mut field = field();
        field.harness.notify(OWNER, field.arrow(ARROW));

        despawn_entities(&mut field.harness.world, &[field.monster], MISS);
        field.harness.settle();

        assert!(field.owner_left().is_empty());
    }

    #[test]
    fn a_by_owner_gadget_with_a_missing_owner_notifies_owner_left_scene() {
        let mut field = field();
        let gone = EntityId::new(open_shen_types::EntityCategory::Monster, 999)
            .unwrap()
            .raw();
        let mut by_owner = field.arrow(ARROW);
        by_owner.is_true_life_time_by_owner = true;
        by_owner.owner_entity_id = gone;

        field.harness.notify(OWNER, by_owner);

        let left = EvtLocalGadgetOwnerLeaveSceneNotify {
            entity_id: gone,
            ..EvtLocalGadgetOwnerLeaveSceneNotify::default()
        };

        let scene = Recipient::Scene { scene: field.scene, except: None };
        assert_eq!(
            field.harness.sent::<EvtLocalGadgetOwnerLeaveSceneNotify>(),
            [(scene, left)]
        );
        assert!(field.gadget(ARROW).is_some());
    }

    fn property(level: u32, level_option: LevelOption) -> GadgetCombatProperty {
        GadgetCombatProperty {
            level,
            level_option,
            ..GadgetCombatProperty::default()
        }
    }

    #[test]
    fn the_creator_option_takes_the_owners_level() {
        let creator = property(90, LevelOption::Creator);
        assert_eq!(
            client_gadget_level(Some(&creator), Some(36), Some(8), None),
            36
        );
        assert_eq!(client_gadget_level(Some(&creator), None, Some(8), None), 90);
    }

    #[test]
    fn the_world_level_option_takes_the_senders_world_level() {
        let world = property(90, LevelOption::WorldLevel);
        assert_eq!(
            client_gadget_level(Some(&world), Some(36), Some(8), None),
            8
        );
        assert_eq!(
            client_gadget_level(Some(&world), Some(36), Some(0), None),
            1
        );
    }

    #[test]
    fn the_dungeon_level_option_takes_the_dungeon_revise_level() {
        let dungeon = property(70, LevelOption::DungeonLevel);
        let plain = property(90, LevelOption::None);
        assert_eq!(
            client_gadget_level(Some(&dungeon), Some(36), Some(8), Some(25)),
            25
        );
        assert_eq!(
            client_gadget_level(Some(&plain), Some(36), Some(8), Some(25)),
            90
        );
    }

    #[test]
    fn no_option_or_no_property_takes_the_config_level_or_one() {
        let plain = property(90, LevelOption::None);
        let dungeon = property(70, LevelOption::DungeonLevel);
        let unset = property(0, LevelOption::None);

        assert_eq!(
            client_gadget_level(Some(&plain), Some(36), Some(8), None),
            90
        );
        assert_eq!(
            client_gadget_level(Some(&dungeon), Some(36), Some(8), None),
            70
        );
        assert_eq!(
            client_gadget_level(Some(&unset), Some(36), Some(8), None),
            1
        );
        assert_eq!(client_gadget_level(None, Some(36), Some(8), None), 1);
    }

    #[test]
    fn a_client_gadget_with_hp_spawns_with_its_fight_props() {
        let mut field = field();
        let mut crate_gadget = field.arrow(ARROW);
        crate_gadget.config_id = CRATE.0;

        field.harness.notify(OWNER, crate_gadget);

        let spawned = field.gadget(ARROW).expect("the crate is in the scene");
        let world = &field.harness.world;
        let hp = world.get::<FightProps>(spawned).map(FightProps::cur_hp);
        assert_eq!(hp, Some(100.0));
        assert_eq!(world.get::<CreatureLevel>(spawned), Some(&CreatureLevel(1)));
        assert_eq!(
            world.get::<Life>(spawned).map(|life| life.state),
            Some(LifeState::Alive)
        );
    }

    #[test]
    fn a_propless_client_gadget_copies_its_prop_owners_props() {
        let mut field = field();
        field.harness.give_hp(field.monster, 300.0);
        let mut field_gadget = field.arrow(ARROW);
        field_gadget.prop_owner_entity_id = field.harness.entity_id(field.avatar).raw();

        field.harness.notify(OWNER, field_gadget);

        let spawned = field.gadget(ARROW).expect("the field is in the scene");
        let world = &field.harness.world;
        let hp = world.get::<FightProps>(spawned).map(FightProps::cur_hp);
        assert_eq!(hp, Some(100.0));
        assert_eq!(
            world.get::<Life>(spawned).map(|life| life.state),
            Some(LifeState::Alive)
        );
    }

    #[test]
    fn a_propless_client_gadget_without_a_prop_owner_copies_its_owners_props() {
        let mut field = field();
        field.harness.give_hp(field.monster, 300.0);
        let mut field_gadget = field.arrow(ARROW);
        field_gadget.prop_owner_entity_id = 0;

        field.harness.notify(OWNER, field_gadget);

        let spawned = field.gadget(ARROW).expect("the field is in the scene");
        let hp = field
            .harness
            .world
            .get::<FightProps>(spawned)
            .map(FightProps::cur_hp);
        assert_eq!(hp, Some(300.0));
    }

    #[test]
    fn a_guest_sees_a_propless_client_gadget_alive() {
        let mut field = field();
        field.harness.add_guest();
        field.harness.enter(GUEST, field.scene, AT);
        field.harness.give_hp(field.monster, 300.0);
        field.harness.sent_kinds();

        field.harness.notify(OWNER, field.arrow(ARROW));

        let appeared = field.harness.sent::<SceneEntityAppearNotify>();
        let info = &appeared[0].1.entity_list[0];
        assert_eq!(
            (info.entity_id, info.life_state),
            (ARROW, LifeState::Alive.code())
        );
    }

    #[test]
    fn a_client_gadget_spawns_in_the_notifys_room() {
        let mut harness = Harness::new(&[]);
        let room = harness.room();
        harness.enter(OWNER, room, AT);
        let notify = EvtCreateGadgetNotify {
            init_pos: Some(Vector { x: 150.0, y: 1.5, z: 152.0, ..Vector::default() }),
            config_id: PLAIN.0,
            entity_id: ARROW,
            forward_type: ForwardType::ONLY_SERVER,
            room_id: 2,
            ..EvtCreateGadgetNotify::default()
        };

        harness.notify(OWNER, notify);

        let arrow = entity_by_id(&harness.world, room, EntityId::from_raw(ARROW)).unwrap();
        assert_eq!(room_of(&harness.world, arrow), 2);
    }

    #[test]
    fn a_sight_group_gadget_is_seen_exactly_with_its_owner() {
        let mut field = field();
        let mut grouped = field.arrow(ARROW);
        grouped.sight_group_with_owner = true;

        field.harness.notify(OWNER, grouped);

        let arrow = field.gadget(ARROW).unwrap();
        assert_eq!(
            field.harness.world.get::<Visibility>(arrow),
            Some(&Visibility::WithOwner(field.monster))
        );
    }

    #[test]
    fn a_sight_group_gadget_owned_by_a_member_joins_the_members_group() {
        let mut field = field();
        let mut grouped = field.arrow(ARROW);
        grouped.sight_group_with_owner = true;
        field.harness.notify(OWNER, grouped.clone());
        grouped.entity_id = ARROW + 1;
        grouped.owner_entity_id = ARROW;

        field.harness.notify(OWNER, grouped);

        let second = field.gadget(ARROW + 1).unwrap();
        assert_eq!(
            field.harness.world.get::<Visibility>(second),
            Some(&Visibility::WithOwner(field.monster))
        );
    }

    #[test]
    fn a_sight_group_gadget_without_an_owner_is_seen_by_range() {
        let mut field = field();
        let mut grouped = field.arrow(ARROW);
        grouped.sight_group_with_owner = true;
        grouped.owner_entity_id = 0;

        field.harness.notify(OWNER, grouped);

        let arrow = field.gadget(ARROW).unwrap();
        assert!(matches!(
            field.harness.world.get::<Visibility>(arrow),
            Some(Visibility::Range(_))
        ));
    }

    const SUPERCONDUCT: &str = "ElementAbility_Superconductor";
    const SUPERCONDUCT_SITE: LocalId = LocalId::AbilityAction { config: 0, action: 0 };

    /// The plain pack with a Superconduct ability of one modifier and one attack site.
    fn superconduct_data() -> ResourcePack {
        let action = ConfigAction {
            kind: ActionKind::TriggerAttackEvent,
            type_name: ConfigTypeName("TriggerAttackEvent".into()),
            target: ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::Attack(Box::new(AttackInfo {
                attack_tag: "SuperconductorDamage".to_owned(),
                ..AttackInfo::default()
            })),
        };

        let modifier = ConfigModifier {
            name: "A".to_owned(),
            state: None,
            hp_threshold_ratio: None,
            duration: None,
            properties: Vec::new(),
            is_limited_properties: false,
            element: None,
        };

        let config = ConfigAbility {
            name: SUPERCONDUCT.to_owned(),
            hash: AbilityHash::of(SUPERCONDUCT),
            is_dynamic: false,
            modifiers: vec![modifier],
            specials: Default::default(),
            sites: [(SUPERCONDUCT_SITE, Site::Action(action))]
                .into_iter()
                .collect::<Sites>(),
        };

        let mut ability = crate::testing::monster_configs();
        ability.configs = AbilityConfigs::from_configs("test", [config]).unwrap();
        let mut data = crate::testing::pack();
        data.set_ability(ability);

        data
    }

    #[test]
    fn a_superconduct_chain_counts_each_kill_for_the_gadget_s_player() {
        let source = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {HILI}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }}, \
               {{ config_id = 2, monster_id = {HILI}, \
               pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2 }}, rand_weight = 100 }} }}\n"
        );
        let mut harness = Harness::with_data(&[(7, AT, source.as_str())], superconduct_data());
        let scene = harness.big_world();
        let avatar = harness.enter(OWNER, scene, AT);
        let group = harness.group(scene, 7).unwrap();
        let first = harness.monster(group, 1).unwrap();
        let second = harness.monster(group, 2).unwrap();
        harness.give_hp(avatar, 100.0);
        harness.give_hp(first, 100.0);
        harness.give_hp(second, 100.0);
        harness
            .world
            .entity_mut(avatar)
            .insert(Avatar { avatar_id: AvatarId(10000042) });

        let mut field = Field { harness, scene, monster: first, avatar };
        let mut skill = field.arrow(ARROW);
        skill.owner_entity_id = field.harness.entity_id(avatar).raw();
        skill.prop_owner_entity_id = skill.owner_entity_id;
        skill.target_entity_id = field.harness.entity_id(first).raw();
        field.harness.notify(OWNER, skill);

        let hash = AbilityHash::of(SUPERCONDUCT);
        let instance = add_ability(
            &mut field.harness.world,
            scene,
            hash,
            DEFAULT_OVERRIDE,
            Origin::Client,
        )
        .unwrap();
        let first_id = field.harness.entity_id(first).raw();
        let change = AbilityMetaModifierChange {
            apply_entity_id: ARROW,
            parent_ability_name: Some(AbilityString {
                r#type: Some(ability_string::Type::Str(SUPERCONDUCT.to_owned())),
                ..AbilityString::default()
            }),
            ..AbilityMetaModifierChange::default()
        };

        let entry = AbilityInvokeEntry {
            head: Some(AbilityInvokeEntryHead {
                instanced_ability_id: instance.0,
                instanced_modifier_id: 3,
                target_id: SCENE_ENTITY_ID.raw(),
                ..AbilityInvokeEntryHead::default()
            }),
            ability_data: AbilityData::AbilityMetaModifierChange(change),
            entity_id: first_id,
            forward_type: ForwardType::TO_ALL_EXCEPT_CUR,
            ..AbilityInvokeEntry::default()
        };

        let invokes = AbilityInvocationsNotify {
            invokes: vec![entry],
            ..AbilityInvocationsNotify::default()
        };

        field.harness.notify(OWNER, invokes);

        let chain = AttackResult {
            attacker_id: ARROW,
            damage: 1454.0,
            element_type: ElementType::Electric.code(),
            ability_identifier: Some(AbilityIdentifier {
                ability_caster_id: SCENE_ENTITY_ID.raw(),
                instanced_ability_id: instance.0,
                instanced_modifier_id: 3,
                modifier_owner_id: first_id,
                local_id: SUPERCONDUCT_SITE.encode(),
                ..AbilityIdentifier::default()
            }),
            ..AttackResult::default()
        };

        let ctx = InvokeCtx {
            uid: OWNER,
            player: field.harness.player(OWNER),
            scene,
            peer: PeerId(1),
        };

        let mut appliers = Vec::new();
        for victim in [first, second] {
            let attack = AttackResult {
                defense_id: field.harness.entity_id(victim).raw(),
                ..chain.clone()
            };

            let verdict = validate_hit(
                &field.harness.world,
                &ctx,
                &attack,
                &CombatLimits::default(),
            );
            let HitVerdict::Apply(accepted) = verdict else {
                panic!("the chain's hit is refused: {verdict:?}");
            };

            appliers.push(accepted.source.applier);

            let entry = CombatInvokeEntry {
                combat_data: CombatData::EvtBeingHit(EvtBeingHitInfo {
                    attack_result: Some(attack),
                    ..EvtBeingHitInfo::default()
                }),
                forward_type: ForwardType::TO_ALL,
                ..CombatInvokeEntry::default()
            };

            let hits = CombatInvocationsNotify {
                invoke_list: vec![entry],
                ..CombatInvocationsNotify::default()
            };

            field.harness.notify(OWNER, hits);
            field.harness.settle();
        }

        let arrow = Some(EntityId::from_raw(ARROW));
        assert_eq!(appliers, [arrow, arrow]);
        let watched = field.harness.events::<WatchedReaction>();
        let seen: Vec<_> = watched
            .iter()
            .map(|seen| (seen.uid, seen.target, seen.reaction, seen.is_die))
            .collect();
        let killed = |target| (OWNER, target, ReactionType::SUPERCONDUCTOR, true);
        assert_eq!(seen, [killed(first), killed(second)]);
    }
}
