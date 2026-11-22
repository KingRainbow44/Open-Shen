//! Widget uses that change the world: the use requests, widget gadgets and `ApplyWidgetEffect`.

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::ApplyWidgetEffect;
use open_shen_feature_widget::anchor::{AnchorOp, on_anchor_op};
use open_shen_feature_widget::config::AbilityScope;
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_feature_widget::use_plan::{
    Retract, UseContext, WidgetEffect, WidgetUsePlan, apply_use, check_bag_use, check_quick_use,
};
use open_shen_proto::game::{
    AnchorPointOpReq, AnchorPointOpRsp, GadgetBornType, QuickUseWidgetReq, QuickUseWidgetRsp,
    UseWidgetCreateGadgetReq, UseWidgetCreateGadgetRsp, VisionType, WidgetCreateLocationInfo,
    WidgetCreatorInfo, WidgetCreatorOpType, WidgetDoBagReq, WidgetDoBagRsp, WidgetGadgetData,
    WidgetGadgetDataNotify, WidgetGadgetDestroyNotify, quick_use_widget_req, widget_do_bag_req,
};
use open_shen_resources::WidgetGadgetRow;
use open_shen_types::{GadgetId, PermissionSet, Retcode, SceneId, Uid, UnixMillis, Vec3};
use open_shen_world_ability::{GroupTarget, attach_ability_groups, detach_ability_groups};
use open_shen_world_combat::{BuffId, InCombat, add_avatar_buff};
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, spawn_gadget};
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::current_avatar;
use tracing::debug;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_quick_use);
    r.on_request(on_do_bag);
    r.on_request(on_create_gadget);
    r.on_request(on_anchor_point_op);
    r.on_intent(apply_widget_effect);
    r.on_event(left_scene);
}

/// Official `WidgetGadgetData`: who placed the gadget, where and when.
#[derive(Component, Clone, Copy, Debug)]
struct WidgetGadget {
    owner: Uid,
    scene: SceneId,
    placed: UnixMillis,
}

const DIE: VisionContext = VisionContext {
    kind: VisionType::DIE,
    param: 0,
};

const MISS: VisionContext = VisionContext {
    kind: VisionType::MISS,
    param: 0,
};

fn on_quick_use(world: &mut World, ctx: &HandlerCtx, req: QuickUseWidgetReq) -> QuickUseWidgetRsp {
    let material = world
        .get::<WidgetSlots>(ctx.player)
        .and_then(|slots| slots.quick_use)
        .unwrap_or_default();
    let result = quick_use(world, ctx, &req);
    QuickUseWidgetRsp {
        material_id: material.0,
        retcode: retcode(result),
        ..QuickUseWidgetRsp::default()
    }
}

/// Official `onQuickUseWidgetReq`, then `quickUseWidgetNew`.
fn quick_use(world: &mut World, ctx: &HandlerCtx, req: &QuickUseWidgetReq) -> Result<(), Retcode> {
    if let Some(quick_use_widget_req::Param::LocationInfo(location)) = &req.param
        && !is_finite(location)
    {
        return Err(Retcode::FLOAT_ERROR);
    }

    let permissions = PermissionSet::empty();
    let cx = context(world, ctx.player, &permissions);
    let plan = check_quick_use(world, ctx.player, req, &cx)?;
    use_widget(world, ctx.player, ctx.uid, plan)
}

/// The Rsp's `material_id` stays 0: official `doBag` never sets it.
fn on_do_bag(world: &mut World, ctx: &HandlerCtx, req: WidgetDoBagReq) -> WidgetDoBagRsp {
    WidgetDoBagRsp {
        retcode: retcode(do_bag(world, ctx, &req)),
        ..WidgetDoBagRsp::default()
    }
}

/// Official `onWidgetDoBagReq`, then `doBag`.
fn do_bag(world: &mut World, ctx: &HandlerCtx, req: &WidgetDoBagReq) -> Result<(), Retcode> {
    if let Some(widget_do_bag_req::OpInfo::LocationInfo(location)) = &req.op_info
        && !is_finite(location)
    {
        return Err(Retcode::FLOAT_ERROR);
    }

    let permissions = PermissionSet::empty();
    let cx = context(world, ctx.player, &permissions);
    let plan = check_bag_use(world, ctx.player, req, &cx)?;
    use_widget(world, ctx.player, ctx.uid, plan)
}

/// Official 3.4 has no handler: taken as a bag use that creates at the request's place.
fn on_create_gadget(
    world: &mut World,
    ctx: &HandlerCtx,
    req: UseWidgetCreateGadgetReq,
) -> UseWidgetCreateGadgetRsp {
    let location = WidgetCreateLocationInfo {
        pos: req.pos,
        rot: req.rot,
        ..WidgetCreateLocationInfo::default()
    };
    let creator = WidgetCreatorInfo {
        location_info: Some(location),
        op_type: WidgetCreatorOpType::NONE,
        ..WidgetCreatorInfo::default()
    };
    let bag = WidgetDoBagReq {
        material_id: req.material_id,
        op_info: Some(widget_do_bag_req::OpInfo::WidgetCreatorInfo(creator)),
        ..WidgetDoBagReq::default()
    };

    UseWidgetCreateGadgetRsp {
        retcode: retcode(do_bag(world, ctx, &bag)),
        material_id: req.material_id,
        ..UseWidgetCreateGadgetRsp::default()
    }
}

/// Official `onAnchorPointOpReq`: 1 teleports, 2 removes, anything else is `FAIL`.
fn on_anchor_point_op(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AnchorPointOpReq,
) -> AnchorPointOpRsp {
    let result = AnchorOp::from_client(req.anchor_point_op_type)
        .ok_or(Retcode::FAIL)
        .and_then(|op| on_anchor_op(world, ctx.player, req.anchor_point_id, op))
        .and_then(|effect| execute(world, ctx.player, ctx.uid, effect));
    AnchorPointOpRsp {
        anchor_point_op_type: req.anchor_point_op_type,
        anchor_point_id: req.anchor_point_id,
        retcode: retcode(result),
        ..AnchorPointOpRsp::default()
    }
}

/// A side-local request's effect; an intent has no reply, so a refusal only logs.
fn apply_widget_effect(world: &mut World, intent: ApplyWidgetEffect) {
    let uid = intent.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("widget effect for {uid}, who left this world, dropped");
    };
    let effect = intent.effect;
    let described = format!("{effect:?}");
    if let Err(retcode) = execute(world, player, uid, effect) {
        debug!("widget effect {described} for {uid} refused: {retcode:?}");
    }
}

/// Official `destroyGadgetByScene` on `LeaveSceneEvent`.
fn left_scene(world: &mut World, event: &LeftScene) {
    let left: Vec<Entity> = owned(world, event.uid)
        .into_iter()
        .filter(|(_, placed)| placed.scene == event.scene_id)
        .map(|(entity, _)| entity)
        .collect();
    despawn_entities(world, &left, MISS);
}

fn retcode(result: Result<(), Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

/// Official `Vector3::isValid` on both vectors of the request.
fn is_finite(location: &WidgetCreateLocationInfo) -> bool {
    let finite = |vector: &Option<_>| {
        let vector = vector.as_ref().map(from_vector).unwrap_or_default();
        [vector.x, vector.y, vector.z]
            .iter()
            .all(|axis| axis.is_finite())
    };
    finite(&location.pos) && finite(&location.rot)
}

/// Permissions live on the locator, out of the world's reach: `is_force_ignore_cd` is ignored.
fn context<'a>(world: &World, player: Entity, permissions: &'a PermissionSet) -> UseContext<'a> {
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id)
        .unwrap_or_default();
    let avatar = current_avatar(world, player).and_then(|avatar| world.get::<Transform>(avatar));
    let at = avatar.copied().unwrap_or_default();
    UseContext {
        scene,
        avatar_pos: at.pos,
        avatar_rot: at.rot,
        permissions,
    }
}

/// The world checks, `apply_use` and the effect; a creator creates before its cooldown starts.
fn use_widget(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    match plan.effect.clone() {
        WidgetEffect::CreateGadget {
            gadget,
            pos,
            rot,
            retract,
        } => {
            create(world, player, uid, &plan, gadget, pos, retract)?;
            spawn(world, player, uid, gadget, pos, rot)
                .inspect_err(|_| fail_group(world, player, &plan))?;
            apply_use(world, player, plan);
            Ok(())
        }
        WidgetEffect::SpawnGadget { .. } => {
            check_spawn(world, player)?;
            let effect = apply_use(world, player, plan);
            execute(world, player, uid, effect)
        }
        _ => {
            let effect = apply_use(world, player, plan);
            execute(world, player, uid, effect)
        }
    }
}

/// Official `WidgetGadgetMgr::onCreate` up to the spawn; `RETRACT_AND_CREATE` retracts first.
fn create(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: &WidgetUsePlan,
    gadget: GadgetId,
    pos: Vec3,
    retract: Retract,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let row = *data
        .widget()
        .gadget(gadget)
        .ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let kind = world.get::<ScenePresence>(player).map(|at| at.kind);
    check_before_use(kind)?;
    if retract == Retract::Oldest
        && let Some(oldest) = oldest(&owned_of(world, uid, gadget))
    {
        retract_entity(world, oldest);
    }

    let placement = placement(world, player, uid, gadget);
    refuse_create(&row, &placement, pos).inspect_err(|_| fail_group(world, player, plan))
}

/// Official `checkGadgetCreate` refusals restart the group as a failure.
fn fail_group(world: &mut World, player: Entity, plan: &WidgetUsePlan) {
    cooldown::start_and_notify(world, player, plan.group, UseOutcome::Fail);
}

/// Official `checkBeforeUse`: the material is the player side's, the scene is checked here.
fn check_before_use(kind: Option<SceneKind>) -> Result<(), Retcode> {
    match kind {
        None | Some(SceneKind::Dungeon) => Err(Retcode::NOT_IN_WORLD_SCENE),
        Some(_) => Ok(()),
    }
}

/// What `checkGadgetCreate` reads from the world, gathered so the rule stays testable.
#[derive(Clone, Debug, Default, PartialEq)]
struct Placement {
    owned: usize,
    avatar: Option<Vec3>,
    /// The current avatars of the scene's players in combat, the requester's included.
    fighting: Vec<Vec3>,
}

fn placement(world: &mut World, player: Entity, uid: Uid, gadget: GadgetId) -> Placement {
    let owned = owned_of(world, uid, gadget).len();
    let avatar = avatar_pos(world, player);
    let scene = world.get::<ScenePresence>(player).map(|at| at.scene);
    let mut players = world.query::<(Entity, &ScenePresence)>();
    let in_scene: Vec<Entity> = players
        .iter(world)
        .filter(|(_, at)| Some(at.scene) == scene)
        .map(|(entity, _)| entity)
        .collect();
    let fighting = in_scene
        .into_iter()
        .filter_map(|other| current_avatar(world, other))
        .filter(|avatar| world.get::<InCombat>(*avatar).is_some())
        .filter_map(|avatar| world.get::<Transform>(avatar).map(|at| at.pos))
        .collect();

    Placement {
        owned,
        avatar,
        fighting,
    }
}

/// Official `checkGadgetCreate`: the player's count, the avatar, its distance, combat nearby.
fn refuse_create(row: &WidgetGadgetRow, at: &Placement, pos: Vec3) -> Result<(), Retcode> {
    if at.owned >= row.max_count_by_player as usize {
        return Err(Retcode::GADGET_BUILDER_EXCEED_MAX_COUNT);
    }
    let avatar = at.avatar.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    if pos.distance(avatar) > row.distance_destroy_distance {
        return Err(Retcode::DISTANCE_LONG);
    }
    let near = |fighter: &Vec3| fighter.distance(avatar) <= row.combat_destroy_distance;
    if row.is_combat_destroy && at.fighting.iter().any(near) {
        return Err(Retcode::WIDGET_IN_COMBAT);
    }
    Ok(())
}

/// Official `WidgetGadgetBuilder::onQuickUse`'s home and avatar checks, for every placed gadget.
fn check_spawn(world: &World, player: Entity) -> Result<(), Retcode> {
    let kind = world.get::<ScenePresence>(player).map(|at| at.kind);
    if matches!(kind, Some(SceneKind::HomeWorld | SceneKind::HomeRoom)) {
        return Err(Retcode::CANT_USE_WIDGET_IN_HOME_SCENE);
    }
    if current_avatar(world, player).is_none() {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    Ok(())
}

/// Runs one effect for the player; detection and scans have no world side here yet.
fn execute(
    world: &mut World,
    player: Entity,
    uid: Uid,
    effect: WidgetEffect,
) -> Result<(), Retcode> {
    match effect {
        WidgetEffect::None => Ok(()),
        // Lasting time and distance destruction are not built: the gadget stays until retracted.
        WidgetEffect::SpawnGadget {
            gadget,
            pos,
            rot,
            max_in_scene,
            max_by_player,
            ..
        } => {
            make_room(world, player, uid, gadget, max_in_scene, max_by_player);
            spawn(world, player, uid, gadget, pos, rot)
        }
        WidgetEffect::CreateGadget {
            gadget, pos, rot, ..
        } => spawn(world, player, uid, gadget, pos, rot),
        WidgetEffect::RetractGadget { entity_id } => {
            let own = owned(world, uid);
            let found = own.iter().find(|(entity, _)| {
                world
                    .get::<InScene>(*entity)
                    .is_some_and(|at| at.id.raw() == entity_id)
            });
            let (entity, _) = found.ok_or(Retcode::FAIL)?;
            retract_entity(world, *entity);
            Ok(())
        }
        WidgetEffect::AttachAbility { group, scope } => {
            attach_ability_groups(world, player, target(scope), [group.as_str()]);
            Ok(())
        }
        WidgetEffect::DetachAbility { group, scope } => {
            detach_ability_groups(world, player, target(scope), [group.as_str()]);
            Ok(())
        }
        WidgetEffect::AddAvatarBuff { buff } => {
            let avatar = current_avatar(world, player).ok_or(Retcode::FAIL)?;
            add_avatar_buff(world, avatar, BuffId(buff), 0).map_err(|error| {
                debug!("widget buff {buff} for {uid} not added: {error}");
                Retcode::FAIL
            })
        }
        WidgetEffect::Transfer { scene, pos, rot } => {
            let dest = TransferDest::Pos {
                scene_id: scene,
                pos,
                rot: Some(rot),
            };
            begin_transfer(world, player, dest, TransferReason::TransPoint).map(drop)
        }
        unbuilt => {
            debug!("widget effect {unbuilt:?} for {uid} has no world side yet");
            Ok(())
        }
    }
}

const fn target(scope: AbilityScope) -> GroupTarget {
    match scope {
        AbilityScope::Team => GroupTarget::Team,
        AbilityScope::NoneFilter => GroupTarget::Avatars,
    }
}

/// Retracts the player's oldest past `max_by_player`, then the scene's oldest past `max_in_scene`.
fn make_room(
    world: &mut World,
    player: Entity,
    uid: Uid,
    gadget: GadgetId,
    max_in_scene: u32,
    max_by_player: u32,
) {
    let own = owned_of(world, uid, gadget);
    if max_by_player > 0
        && own.len() >= max_by_player as usize
        && let Some(oldest) = oldest(&own)
    {
        retract_entity(world, oldest);
    }

    let scene = world.get::<ScenePresence>(player).map(|at| at.scene_id);
    let in_scene: Vec<(Entity, WidgetGadget)> = all_widget_gadgets(world)
        .into_iter()
        .filter(|(entity, placed)| {
            Some(placed.scene) == scene && gadget_of(world, *entity) == Some(gadget)
        })
        .collect();
    if max_in_scene > 0
        && in_scene.len() >= max_in_scene as usize
        && let Some(oldest) = oldest(&in_scene)
    {
        retract_entity(world, oldest);
    }
}

/// Official `createGadgetAndEnterScene`, then `notifyGadgetData`.
fn spawn(
    world: &mut World,
    player: Entity,
    uid: Uid,
    gadget: GadgetId,
    pos: Vec3,
    rot: Vec3,
) -> Result<(), Retcode> {
    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::NOT_IN_WORLD_SCENE)?;
    let spawn = GadgetSpawn {
        entity: None,
        scene: presence.scene,
        gadget_id: gadget,
        pos,
        rot,
        born: GadgetBornType::NONE,
        state: 0,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };
    let entity = spawn_gadget(world, spawn).map_err(|error| {
        debug!("widget gadget {gadget:?} for {uid} not spawned: {error}");
        Retcode::FAIL
    })?;

    let placed = WidgetGadget {
        owner: uid,
        scene: presence.scene_id,
        placed: world.resource::<WallClock>().now(),
    };
    world.entity_mut(entity).insert(placed);
    notify_gadget_data(world, uid, gadget);
    Ok(())
}

/// Official `destroyGadgetAndLeaveScene`: vision `DIE`, the destroy notify, then the list.
fn retract_entity(world: &mut World, entity: Entity) {
    let Some(placed) = world.get::<WidgetGadget>(entity).copied() else {
        return;
    };
    let gadget = gadget_of(world, entity);
    let entity_id = world.get::<InScene>(entity).map(|at| at.id.raw());

    despawn_entities(world, &[entity], DIE);
    if let Some(entity_id) = entity_id {
        let destroyed = WidgetGadgetDestroyNotify {
            entity_id,
            ..WidgetGadgetDestroyNotify::default()
        };
        send(world, Recipient::Player(placed.owner), destroyed);
    }
    if let Some(gadget) = gadget {
        notify_gadget_data(world, placed.owner, gadget);
    }
}

fn notify_gadget_data(world: &mut World, uid: Uid, gadget: GadgetId) {
    let entity_ids = owned_of(world, uid, gadget)
        .into_iter()
        .filter_map(|(entity, _)| world.get::<InScene>(entity).map(|at| at.id.raw()))
        .collect();
    let data = WidgetGadgetData {
        gadget_id: gadget.0,
        gadget_entity_id_list: entity_ids,
        ..WidgetGadgetData::default()
    };
    let notify = WidgetGadgetDataNotify {
        widget_gadget_data: Some(data),
        ..WidgetGadgetDataNotify::default()
    };
    send(world, Recipient::Player(uid), notify);
}

fn avatar_pos(world: &World, player: Entity) -> Option<Vec3> {
    let avatar = current_avatar(world, player)?;
    world.get::<Transform>(avatar).map(|at| at.pos)
}

fn gadget_of(world: &World, entity: Entity) -> Option<GadgetId> {
    world
        .get::<open_shen_world_gadget::Gadget>(entity)
        .map(|gadget| gadget.gadget_id)
}

fn all_widget_gadgets(world: &mut World) -> Vec<(Entity, WidgetGadget)> {
    let mut placed = world.query::<(Entity, &WidgetGadget)>();
    placed
        .iter(world)
        .map(|(entity, at)| (entity, *at))
        .collect()
}

fn owned(world: &mut World, uid: Uid) -> Vec<(Entity, WidgetGadget)> {
    let mut all = all_widget_gadgets(world);
    all.retain(|(_, placed)| placed.owner == uid);
    all
}

fn owned_of(world: &mut World, uid: Uid, gadget: GadgetId) -> Vec<(Entity, WidgetGadget)> {
    let mut own = owned(world, uid);
    own.retain(|(entity, _)| gadget_of(world, *entity) == Some(gadget));
    own
}

/// Official `findOldestEntityId`: the first placed; spawn order breaks a tie.
fn oldest(placed: &[(Entity, WidgetGadget)]) -> Option<Entity> {
    placed
        .iter()
        .min_by_key(|(entity, at)| (at.placed, entity.index()))
        .map(|(entity, _)| *entity)
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::Vector;

    use super::*;

    const POT: WidgetGadgetRow = WidgetGadgetRow {
        max_count_by_player: 1,
        max_count_in_scene: 1,
        is_distance_destroy: true,
        distance_destroy_distance: 80.0,
        is_combat_destroy: true,
        combat_destroy_distance: 40.0,
    };

    const AVATAR: Vec3 = Vec3::new(100.0, 200.0, 300.0);

    fn alone() -> Placement {
        Placement {
            owned: 0,
            avatar: Some(AVATAR),
            fighting: Vec::new(),
        }
    }

    #[test]
    fn a_non_finite_location_is_a_float_error() {
        let vector = |x| {
            Some(Vector {
                x,
                ..Vector::default()
            })
        };
        let fine = WidgetCreateLocationInfo {
            pos: vector(1.0),
            rot: None,
            ..WidgetCreateLocationInfo::default()
        };
        let broken = WidgetCreateLocationInfo {
            rot: vector(f32::NAN),
            ..fine.clone()
        };
        let endless = WidgetCreateLocationInfo {
            pos: vector(f32::INFINITY),
            ..fine.clone()
        };

        assert!(is_finite(&fine));
        assert!(!is_finite(&broken) && !is_finite(&endless));
    }

    #[test]
    fn the_creator_is_refused_in_a_dungeon_and_past_the_player_cap() {
        let full = Placement {
            owned: 1,
            ..alone()
        };

        assert_eq!(
            check_before_use(Some(SceneKind::Dungeon)),
            Err(Retcode::NOT_IN_WORLD_SCENE)
        );
        assert_eq!(check_before_use(Some(SceneKind::HomeWorld)), Ok(()));
        assert_eq!(
            refuse_create(&POT, &full, AVATAR),
            Err(Retcode::GADGET_BUILDER_EXCEED_MAX_COUNT)
        );
        assert_eq!(refuse_create(&POT, &alone(), AVATAR), Ok(()));
    }

    #[test]
    fn a_place_beyond_the_destroy_distance_is_too_long() {
        let near = AVATAR + Vec3::new(79.0, 0.0, 0.0);
        let far = AVATAR + Vec3::new(0.0, 0.0, 81.0);
        let no_avatar = Placement {
            avatar: None,
            ..alone()
        };

        assert_eq!(refuse_create(&POT, &alone(), near), Ok(()));
        assert_eq!(
            refuse_create(&POT, &alone(), far),
            Err(Retcode::DISTANCE_LONG)
        );
        assert_eq!(
            refuse_create(&POT, &no_avatar, near),
            Err(Retcode::CAN_NOT_FIND_AVATAR)
        );
    }

    #[test]
    fn a_fighting_player_nearby_refuses_a_combat_destroyed_gadget() {
        let nearby = Placement {
            fighting: vec![AVATAR + Vec3::new(30.0, 0.0, 0.0)],
            ..alone()
        };
        let distant = Placement {
            fighting: vec![AVATAR + Vec3::new(50.0, 0.0, 0.0)],
            ..alone()
        };
        let peaceful = WidgetGadgetRow {
            is_combat_destroy: false,
            ..POT
        };

        assert_eq!(
            refuse_create(&POT, &nearby, AVATAR),
            Err(Retcode::WIDGET_IN_COMBAT)
        );
        assert_eq!(refuse_create(&POT, &distant, AVATAR), Ok(()));
        assert_eq!(refuse_create(&peaceful, &nearby, AVATAR), Ok(()));
    }

    #[test]
    fn the_oldest_widget_gadget_is_the_first_placed() {
        let mut world = World::new();
        let [first, second, third] = [(); 3].map(|_| world.spawn_empty().id());
        let at = |placed| WidgetGadget {
            owner: Uid(10001),
            scene: SceneId(3),
            placed: UnixMillis(placed),
        };
        let placed = [(second, at(2_000)), (first, at(1_000)), (third, at(1_000))];

        assert_eq!(oldest(&placed), Some(first));
        assert_eq!(oldest(&[]), None);
    }
}
