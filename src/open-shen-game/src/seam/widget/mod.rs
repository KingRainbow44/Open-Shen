//! Widget uses that change the world: the use requests, widget gadgets and `ApplyWidgetEffect`.

mod capture;
mod detect;
mod hit_tree;
#[cfg(feature = "feature-exploration")]
mod light_stone;
mod miracle_ring;
mod place;
#[cfg(feature = "feature-exploration")]
mod seeker;
mod tea_table;
#[cfg(feature = "feature-exploration")]
mod toy_crystal;
#[cfg(feature = "feature-activity")]
mod treasure_detector;

pub(crate) use capture::avatar::settle as settle_avatar_catch;
pub(crate) use capture::capture_by_console;
#[cfg(feature = "feature-exploration")]
pub(super) use light_stone::play_status_changed as light_stone_play_status_changed;

use std::collections::BTreeMap;
use std::time::Duration;

use bevy_ecs::query::QueryState;
use open_shen_ecs::prelude::*;
use open_shen_feature_widget::config::AbilityScope;
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::kind::{self, WidgetKind};
use open_shen_feature_widget::report::{collector_data, notify_detectors};
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_feature_widget::slot::active::WidgetPlaceRead;
use open_shen_feature_widget::state::{AnchorPoint, WidgetState};
use open_shen_feature_widget::use_plan::{
    Retract, UseContext, WidgetEffect, WidgetUsePlan, apply_use, check_bag_use, check_quick_use,
};
use open_shen_feature_widget::widgets::anchor::{AnchorOp, anchor_config, on_anchor_op};
use open_shen_feature_widget::widgets::attach_group;
use open_shen_feature_widget::widgets::weather_wizard;
use open_shen_feature_widget::{AnchorPointsExpired, ApplyWidgetEffect, WidgetSlotsChanged};
use open_shen_player_quest::{QuestTrigger, WorldReads, trigger};
use open_shen_proto::game::{
    AnchorPointOpReq, AnchorPointOpRsp, ClientDetectorResult, GadgetBornType, QuickUseWidgetReq,
    QuickUseWidgetRsp, UseWidgetCreateGadgetReq, UseWidgetCreateGadgetRsp, VisionType,
    WidgetCreateLocationInfo, WidgetCreatorInfo, WidgetCreatorOpType, WidgetDoBagReq,
    WidgetDoBagRsp, WidgetGadgetAllDataNotify, WidgetGadgetData, WidgetGadgetDataNotify,
    WidgetGadgetDestroyNotify, quick_use_widget_req, quick_use_widget_rsp, widget_do_bag_req,
};
use open_shen_resources::WidgetGadgetRow;
use open_shen_types::{GadgetId, PermissionSet, Retcode, SceneId, Uid, UnixMillis, Vec3};
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_ability::{GroupTarget, attach_ability_groups, detach_ability_groups};
use open_shen_world_combat::{BuffId, InCombat, add_avatar_buff, add_team_buff};
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, spawn_gadget};
use open_shen_world_gadget::interact::{INTERACT_REJECT_FALLBACK_M, InteractDistance};
use open_shen_world_gadget::vehicle::VehicleEntered;
use open_shen_world_scene::enter::{ScenePresence, TransferDest, TransferReason, begin_transfer};
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::events::{AvatarSwitched, LeftScene, TransferFinished};
use open_shen_world_scene::ids::{InScene, entity_id_order};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::world::WorldState;
use tracing::debug;

use crate::login::Grants;
use crate::login::burst::RANK_WIDGET;

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_quick_use);
    r.on_request(on_do_bag);
    r.on_request(on_create_gadget);
    r.on_request(on_anchor_point_op);
    r.on_request(capture::on_capture_animal);
    r.on_request(hit_tree::on_quick_hit_tree);
    miracle_ring::register(r);
    r.on_intent(apply_widget_effect);
    r.on_event(left_scene);
    r.on_event(detect::gathered);
    r.on_event(detect::gadget_died);
    r.on_event(respawn_anchor_gadgets);
    r.on_event(anchors_expired);
    r.on_event(avatar_switched);
    r.on_event(vehicle_entered);
    r.on_event(transfer_finished);
    r.on_event(capture::avatar::avatar_capture_requested);
    #[cfg(feature = "feature-activity")]
    {
        r.on_event(treasure_detector::slots_changed);
        r.on_player(PlayerPhase::Leaving, treasure_detector::leaving);
    }

    r.login_notify(RANK_WIDGET, notify_all_gadget_data);
    r.init_world(|world, _| world.insert_resource(WidgetPlaceRead(place::widget_place)));
    #[cfg(feature = "feature-exploration")]
    r.init_world(|world, _| {
        use open_shen_feature_exploration::open_world::regional_play::{
            LightStoneLevel, LightStoneLimit,
        };
        use open_shen_feature_widget::widgets::light_stone::{slotted_energy_limit, slotted_level};

        world.insert_resource(LightStoneLimit(slotted_energy_limit));
        world.insert_resource(LightStoneLevel(slotted_level));
    });

    #[cfg(feature = "feature-exploration")]
    r.on_event(light_stone::slot_changed);
    r.react(|schedule| {
        schedule.add_systems(destroy_near_fights.in_set(Phase::Player));
    });
}

pub(super) fn register_quest(r: &mut Registrar) {
    r.on_event(slots_changed);
    r.on_event(tea_table::party_began);
    r.init_world(|world, _| install_quest_reads(world));
}

/// Runs after `quest::register` installed `WorldReads`, whose slot read it fills in.
fn install_quest_reads(world: &mut World) {
    let mut reads = WorldReads::of(world);
    reads.widget_attached = |world, player, material| {
        let slots = world.get::<WidgetSlots>(player);
        let held = slots.map_or([None, None], |slots| [slots.quick_use, slots.attach_avatar]);
        Some(held.contains(&Some(material)))
    };

    reads.quick_use_widget = |world, player| world.get::<WidgetSlots>(player)?.quick_use;
    world.insert_resource(reads);
}

fn slots_changed(world: &mut World, event: &WidgetSlotsChanged) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    trigger(world, player, QuestTrigger::WidgetSlotsChanged);
}

/// How often creator gadgets are checked for distance.
const DISTANCE_SWEEP: Duration = Duration::from_secs(5);

/// Who placed the gadget, where and when, and through what.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
struct WidgetGadget {
    owner: Uid,
    scene: SceneId,
    pos: Vec3,
    placed: UnixMillis,
    end: Option<UnixMillis>,
    source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Standing {
    scene: SceneId,
    pos: Vec3,
}

/// Only a creator's gadgets get the widget gadget notifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Creator,
    Anchor(u32),
    Placed,
    Bonfire,
}

struct Placing {
    gadget: GadgetId,
    pos: Vec3,
    rot: Vec3,
    lasting: Option<Duration>,
    source: Source,
}

#[derive(Clone, Copy, Debug)]
struct Caps {
    in_scene: u32,
    by_player: u32,
}

const DIE: VisionContext = VisionContext { kind: VisionType::DIE, param: 0 };

const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

fn on_quick_use(world: &mut World, ctx: &HandlerCtx, req: QuickUseWidgetReq) -> QuickUseWidgetRsp {
    let material = world
        .get::<WidgetSlots>(ctx.player)
        .and_then(|slots| slots.quick_use)
        .unwrap_or_default();
    let mut param = None;
    let result = quick_use(world, ctx, &req, &mut param);

    QuickUseWidgetRsp {
        material_id: material.0,
        retcode: retcode(result),
        param,
        ..QuickUseWidgetRsp::default()
    }
}

/// Checks and runs a quick use.
///
/// A detector or collector fills `param`.
fn quick_use(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &QuickUseWidgetReq,
    param: &mut Option<quick_use_widget_rsp::Param>,
) -> Result<(), Retcode> {
    if quick_use_location(req).is_some_and(|location| !is_finite(location)) {
        return Err(Retcode::FLOAT_ERROR);
    }

    let permissions = grants(world, ctx.player);
    let cx = context(world, ctx.player, ctx.uid, &permissions);
    let plan = check_quick_use(world, ctx.player, req, &cx)?;
    let material_id = plan.material;
    let detection = match plan.effect {
        WidgetEffect::DetectNearby { found, .. } => found,
        _ => None,
    };

    use_quick_effect(world, ctx, cx.in_own_world, plan, param)?;

    let collector = collector_data(world, ctx.player, material_id);
    if let Some(collector) = collector {
        *param = Some(quick_use_widget_rsp::Param::ClientCollectorData(collector));
    }

    if let Some(found) = detection {
        let result = ClientDetectorResult {
            is_success: found,
            ..ClientDetectorResult::default()
        };
        *param = Some(quick_use_widget_rsp::Param::ClientDetectorResult(result));
    }

    super::quest::raise(world, ctx.player, QuestTrigger::UseWidget { material_id });

    Ok(())
}

/// Runs the plan's effect for a quick use.
///
/// Detectors answer through `param`.
fn use_quick_effect(
    world: &mut World,
    ctx: &HandlerCtx,
    in_own_world: bool,
    plan: WidgetUsePlan,
    param: &mut Option<quick_use_widget_rsp::Param>,
) -> Result<(), Retcode> {
    match plan.effect {
        WidgetEffect::FindGatherPoint { .. } => {
            let answer = detect::find_gather_point(world, ctx.player, in_own_world, plan);
            *param = answer.data.map(quick_use_widget_rsp::Param::DetectorData);
            answer.result
        }
        #[cfg(feature = "feature-exploration")]
        WidgetEffect::FindSkyCrystal { .. } => {
            let used = light_stone::use_light_stone(world, ctx.player, in_own_world, plan);
            used.map(|found| {
                if let Some(found) = found {
                    *param =
                        Some(quick_use_widget_rsp::Param::SkyCrystalDetectorQuickUseResult(found));
                }
            })
        }
        WidgetEffect::DetectTreasureSpots { .. } => {
            detect::detect_treasure(world, ctx.player, in_own_world, plan)
        }
        #[cfg(feature = "feature-exploration")]
        WidgetEffect::MarkTargets { .. } => {
            seeker::use_compass(world, ctx.player, in_own_world, &plan)
        }
        #[cfg(feature = "feature-exploration")]
        WidgetEffect::None if plan.kind == WidgetKind::ToyCrystal => {
            toy_crystal::use_toy_crystal(world, ctx.player, plan)
        }
        WidgetEffect::ScanEntity { entity_id } => {
            detect::scan(world, ctx.player, ctx.uid, &plan, entity_id)?;
            apply_use(world, ctx.player, plan);
            Ok(())
        }
        _ => use_widget(world, ctx.player, ctx.uid, plan),
    }
}

/// The response's `material_id` stays 0 for a bag use.
fn on_do_bag(world: &mut World, ctx: &HandlerCtx, req: WidgetDoBagReq) -> WidgetDoBagRsp {
    WidgetDoBagRsp {
        retcode: retcode(do_bag(world, ctx, &req)),
        ..WidgetDoBagRsp::default()
    }
}

/// Checks and runs a bag use.
fn do_bag(world: &mut World, ctx: &HandlerCtx, req: &WidgetDoBagReq) -> Result<(), Retcode> {
    if bag_location(req).is_some_and(|location| !is_finite(location)) {
        return Err(Retcode::FLOAT_ERROR);
    }

    let permissions = grants(world, ctx.player);
    let cx = context(world, ctx.player, ctx.uid, &permissions);
    let plan = check_bag_use(world, ctx.player, req, &cx)?;
    let material_id = plan.material;
    use_widget(world, ctx.player, ctx.uid, plan)?;

    super::quest::raise(world, ctx.player, QuestTrigger::UseWidget { material_id });

    Ok(())
}

/// Taken as a bag use that creates at the request's place.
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

/// Op 1 teleports to an anchor point, op 2 removes it, anything else is `FAIL`.
fn on_anchor_point_op(
    world: &mut World,
    ctx: &HandlerCtx,
    req: AnchorPointOpReq,
) -> AnchorPointOpRsp {
    AnchorPointOpRsp {
        anchor_point_op_type: req.anchor_point_op_type,
        anchor_point_id: req.anchor_point_id,
        retcode: retcode(anchor_point_op(world, ctx, &req)),
        ..AnchorPointOpRsp::default()
    }
}

/// Removes or teleports to an anchor point.
///
/// A removed anchor takes its gadget.
fn anchor_point_op(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &AnchorPointOpReq,
) -> Result<(), Retcode> {
    let op = AnchorOp::from_client(req.anchor_point_op_type).ok_or(Retcode::FAIL)?;
    let owner = world.resource::<WorldState>().owner;
    let holder_uid = match anchor_holder(op, owner == ctx.uid, in_home(world, ctx.player))? {
        Holder::Requester => ctx.uid,
        Holder::WorldOwner => owner,
    };

    let holder = world
        .resource::<PlayerIndex>()
        .get(holder_uid)
        .ok_or(Retcode::FAIL)?;

    let effect = on_anchor_op(world, holder, req.anchor_point_id, op);
    drop_orphaned_anchor_gadgets(world, holder, holder_uid);

    execute(world, ctx.player, ctx.uid, effect?, Source::Placed)
}

/// Whose anchor points an op reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder {
    Requester,
    WorldOwner,
}

/// A remove needs the player's own big world.
///
/// A teleport reads the host's anchors, or a home's own.
fn anchor_holder(op: AnchorOp, own_world: bool, in_home: bool) -> Result<Holder, Retcode> {
    match op {
        AnchorOp::Remove if own_world && !in_home => Ok(Holder::Requester),
        AnchorOp::Remove => Err(Retcode::NOT_IN_SELF_SCENE),
        AnchorOp::Teleport if in_home => Ok(Holder::Requester),
        AnchorOp::Teleport => Ok(Holder::WorldOwner),
    }
}

/// A side-local request's effect.
///
/// An intent has no reply, so a refusal only logs.
fn apply_widget_effect(world: &mut World, intent: ApplyWidgetEffect) {
    let uid = intent.uid;
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return debug!("widget effect for {uid}, who left this world, dropped");
    };

    let effect = intent.effect;
    let described = format!("{effect:?}");
    if let Err(retcode) = execute(world, player, uid, effect, Source::Placed) {
        debug!("widget effect {described} for {uid} refused: {retcode:?}");
    }
}

/// Destroys the player's widget gadgets of the scene they left.
fn left_scene(world: &mut World, event: &LeftScene) {
    let left: Vec<Entity> = owned(world, event.uid)
        .into_iter()
        .filter(|(_, placed)| placed.scene == event.scene_id)
        .map(|(entity, _)| entity)
        .collect();
    for entity in left {
        retract_entity(world, entity, MISS);
    }
}

/// Moves the quick-use widget's attach ability group to the new avatar.
fn avatar_switched(world: &mut World, event: &AvatarSwitched) {
    apply_for(world, event.uid, attach_group::on_avatar_changed);
}

/// Takes the quick-use widget's toggled group off on entering a vehicle.
fn vehicle_entered(world: &mut World, event: &VehicleEntered) {
    apply_for(world, event.uid, attach_group::take_off);
}

/// After entering a scene: the weather wizard, the detector notify, the take-off.
fn transfer_finished(world: &mut World, event: &TransferFinished) {
    apply_for(world, event.uid, weather_wizard::refresh);

    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify_detectors(world, player, &BTreeMap::new());
    }

    apply_for(world, event.uid, attach_group::take_off);
}

fn apply_for(
    world: &mut World,
    uid: Uid,
    effect_of: fn(&mut World, Entity) -> Option<WidgetEffect>,
) {
    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    if let Some(effect) = effect_of(world, player) {
        request(world, ApplyWidgetEffect { uid, effect });
    }
}

fn retcode(result: Result<(), Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

/// The location oneof, else the creator's: both place a gadget.
fn quick_use_location(req: &QuickUseWidgetReq) -> Option<&WidgetCreateLocationInfo> {
    match &req.param {
        Some(quick_use_widget_req::Param::LocationInfo(location)) => Some(location),
        Some(quick_use_widget_req::Param::CreatorInfo(creator)) => creator.location_info.as_ref(),
        _ => None,
    }
}

fn bag_location(req: &WidgetDoBagReq) -> Option<&WidgetCreateLocationInfo> {
    match &req.op_info {
        Some(widget_do_bag_req::OpInfo::LocationInfo(location)) => Some(location),
        Some(widget_do_bag_req::OpInfo::WidgetCreatorInfo(creator)) => {
            creator.location_info.as_ref()
        }
        None => None,
    }
}

/// Whether both vectors of the request hold finite numbers.
fn is_finite(location: &WidgetCreateLocationInfo) -> bool {
    let finite = |vector: &Option<_>| {
        let vector = vector.as_ref().map(from_vector).unwrap_or_default();
        [vector.x, vector.y, vector.z]
            .iter()
            .all(|axis| axis.is_finite())
    };

    finite(&location.pos) && finite(&location.rot)
}

fn grants(world: &World, player: Entity) -> PermissionSet {
    world
        .get::<Grants>(player)
        .map(|grants| grants.0.clone())
        .unwrap_or_default()
}

fn context<'a>(
    world: &World,
    player: Entity,
    uid: Uid,
    permissions: &'a PermissionSet,
) -> UseContext<'a> {
    let scene = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene_id)
        .unwrap_or_default();
    let avatar = current_avatar(world, player).and_then(|avatar| world.get::<Transform>(avatar));
    let at = avatar.copied().unwrap_or_default();
    let in_own_world = world.resource::<WorldState>().owner == uid && !in_home(world, player);

    UseContext {
        scene,
        avatar_pos: at.pos,
        avatar_rot: at.rot,
        in_own_world,
        permissions,
    }
}

fn in_home(world: &World, player: Entity) -> bool {
    let kind = world.get::<ScenePresence>(player).map(|at| at.kind);
    matches!(kind, Some(SceneKind::HomeWorld | SceneKind::HomeRoom))
}

/// The world checks, `apply_use` and the effect.
///
/// A creator creates before its cooldown starts.
fn use_widget(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    if let WidgetEffect::CreateGadget { gadget, pos, rot, retract } = plan.effect.clone() {
        create(world, player, uid, &plan, gadget, pos, retract)?;
        let placing = Placing {
            gadget,
            pos,
            rot,
            lasting: None,
            source: Source::Creator,
        };

        spawn(world, player, uid, placing).inspect_err(|_| fail_group(world, player, &plan))?;
        apply_use(world, player, plan);
        return Ok(());
    }

    check_effect(world, player, uid, &plan)?;
    let anchor = plan.kind == WidgetKind::AnchorPoint;
    let placed_as = if plan.kind == WidgetKind::Bonfire {
        Source::Bonfire
    } else {
        Source::Placed
    };

    let effect = apply_use(world, player, plan);
    if anchor {
        drop_orphaned_anchor_gadgets(world, player, uid);
    }

    // Paid by now, so a failed effect is still a use.
    if let Err(retcode) = execute(world, player, uid, effect, placed_as) {
        debug!("widget use by {uid} paid, its effect failed: {retcode:?}");
    }

    Ok(())
}

/// The world-side refusals of an effect, before `apply_use` pays for it.
fn check_effect(
    world: &mut World,
    player: Entity,
    uid: Uid,
    plan: &WidgetUsePlan,
) -> Result<(), Retcode> {
    match plan.effect {
        WidgetEffect::SpawnGadget { gadget, pos, max_in_scene, max_by_player, .. } => {
            let caps = Caps { in_scene: max_in_scene, by_player: max_by_player };
            check_spawn(world, player, uid, plan.kind, gadget, pos, caps)
        }
        WidgetEffect::RetractGadget { entity_id } => creator_gadget(world, uid, entity_id)
            .map(drop)
            .ok_or(Retcode::FAIL),
        WidgetEffect::AddAvatarBuff { .. } => {
            current_avatar(world, player).map(drop).ok_or(Retcode::FAIL)
        }
        _ => Ok(()),
    }
}

/// Checks a creator's spawn, retracting the oldest gadget first when the widget says so.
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
        retract_entity(world, oldest, DIE);
    }

    let placement = placement(world, player, uid, gadget);

    refuse_create(&row, &placement, pos).inspect_err(|_| fail_group(world, player, plan))
}

/// A refused creation restarts the group as a failure.
fn fail_group(world: &mut World, player: Entity, plan: &WidgetUsePlan) {
    cooldown::start_and_notify(world, player, plan.group, UseOutcome::Fail);
}

/// The material is the player side's, so only the scene is checked here.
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

    Placement { owned, avatar, fighting }
}

/// Refuses on the player's count, a missing avatar, its distance or combat nearby.
fn refuse_create(row: &WidgetGadgetRow, at: &Placement, pos: Vec3) -> Result<(), Retcode> {
    if at.owned >= row.max_count_by_player as usize {
        return Err(Retcode::GADGET_BUILDER_EXCEED_MAX_COUNT);
    }

    let avatar = at.avatar.ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let within = pos.distance(avatar) <= row.distance_destroy_distance;
    if !within {
        return Err(Retcode::DISTANCE_LONG);
    }

    let near = |fighter: &Vec3| fighter.distance(avatar) <= row.combat_destroy_distance;
    if row.is_combat_destroy && at.fighting.iter().any(near) {
        return Err(Retcode::WIDGET_IN_COMBAT);
    }

    Ok(())
}

/// What `check_spawn` reads from the world, gathered so the rule stays testable.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Building {
    avatar: Option<Vec3>,
    home: bool,
    /// The default check distance, the const row world-gadget's interact check reads.
    reach: f32,
    owned: usize,
    in_scene: usize,
}

/// Checks a gadget builder's spawn, which never retracts.
fn check_spawn(
    world: &mut World,
    player: Entity,
    uid: Uid,
    kind: WidgetKind,
    gadget: GadgetId,
    pos: Vec3,
    caps: Caps,
) -> Result<(), Retcode> {
    let scene = world.get::<ScenePresence>(player).map(|at| at.scene_id);
    let now = world.resource::<WallClock>().now();
    let in_scene: Vec<(Entity, WidgetGadget)> = all_widget_gadgets(world)
        .into_iter()
        .filter(|(entity, placed)| {
            Some(placed.scene) == scene && gadget_of(world, *entity) == Some(gadget)
        })
        .collect();
    let (expired, live): (Vec<_>, Vec<_>) = in_scene
        .into_iter()
        .partition(|(_, placed)| placed.end.is_some_and(|end| end <= now));
    for (entity, placed) in expired {
        retract_entity(world, entity, end_vision(placed.source));
    }

    let reach = world
        .get_resource::<InteractDistance>()
        .map_or(INTERACT_REJECT_FALLBACK_M, |distance| distance.reject_m);
    let building = Building {
        avatar: avatar_pos(world, player),
        home: in_home(world, player),
        reach,
        owned: live
            .iter()
            .filter(|(_, placed)| placed.owner == uid)
            .count(),
        in_scene: live.len(),
    };

    refuse_spawn(kind, &building, pos, caps)
}

/// Avatar, then home for every placed gadget.
///
/// A builder adds its distance and caps (no retract).
fn refuse_spawn(kind: WidgetKind, at: &Building, pos: Vec3, caps: Caps) -> Result<(), Retcode> {
    let avatar = at.avatar.ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;
    if at.home {
        return Err(Retcode::CANT_USE_WIDGET_IN_HOME_SCENE);
    }

    if kind != WidgetKind::GadgetBuilder {
        return Ok(());
    }

    let within = pos.distance(avatar) <= at.reach;
    if !within {
        return Err(Retcode::DISTANCE_LONG);
    }

    let full = at.in_scene >= caps.in_scene as usize || at.owned >= caps.by_player as usize;
    if full {
        return Err(Retcode::GADGET_BUILDER_EXCEED_MAX_COUNT);
    }

    Ok(())
}

/// Runs one effect for the player.
///
/// Gather finds, scans and treasure detection are `quick_use`'s.
fn execute(
    world: &mut World,
    player: Entity,
    uid: Uid,
    effect: WidgetEffect,
    placed_as: Source,
) -> Result<(), Retcode> {
    match effect {
        WidgetEffect::None | WidgetEffect::DetectNearby { .. } => Ok(()),
        WidgetEffect::SpawnGadget { gadget, pos, rot, lasting, anchor, .. } => {
            let source = anchor.map_or(placed_as, Source::Anchor);
            let placing = Placing { gadget, pos, rot, lasting, source };
            spawn(world, player, uid, placing)
        }
        WidgetEffect::CreateGadget { gadget, pos, rot, .. } => {
            let placing = Placing {
                gadget,
                pos,
                rot,
                lasting: None,
                source: Source::Creator,
            };
            spawn(world, player, uid, placing)
        }
        WidgetEffect::RetractGadget { entity_id } => {
            let entity = creator_gadget(world, uid, entity_id).ok_or(Retcode::FAIL)?;
            retract_entity(world, entity, DIE);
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
        WidgetEffect::AddTeamBuff { buff } => add_team_buff(world, player, BuffId(buff), 0)
            .map_err(|error| {
                debug!("widget team buff {buff} for {uid} not added: {error}");
                Retcode::FAIL
            }),
        WidgetEffect::Transfer { scene, pos, rot } => {
            let dest = TransferDest::Pos { scene_id: scene, pos, rot: Some(rot) };
            begin_transfer(world, player, dest, TransferReason::AnchorPoint).map(drop)
        }
        WidgetEffect::SetTeamGlobalValue { key, value } => {
            let team = team_entity(world, player, uid).ok_or(Retcode::FAIL)?;
            let set = set_server_global_value(world, team, &key, value);
            set.then_some(()).ok_or(Retcode::FAIL)
        }
        unbuilt => {
            debug!("widget effect {unbuilt:?} for {uid} has no world side yet");
            Ok(())
        }
    }
}

/// The player's team entity in their scene.
fn team_entity(world: &World, player: Entity, uid: Uid) -> Option<Entity> {
    let scene = world.get::<ScenePresence>(player)?.scene;
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;

    teams
        .iter(world)
        .find(|(_, team, held)| team.owner == uid && held.scene == scene)
        .map(|(team, _, _)| team)
}

const fn target(scope: AbilityScope) -> GroupTarget {
    match scope {
        AbilityScope::Team => GroupTarget::Team,
        AbilityScope::NoneFilter => GroupTarget::Avatars,
    }
}

/// Spawns the gadget, then sends a creator's gadget data.
fn spawn(world: &mut World, player: Entity, uid: Uid, placing: Placing) -> Result<(), Retcode> {
    let presence = *world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::NOT_IN_WORLD_SCENE)?;
    let gadget = placing.gadget;
    let spawn = GadgetSpawn {
        entity: None,
        scene: presence.scene,
        gadget_id: gadget,
        pos: placing.pos,
        rot: placing.rot,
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

    let placed = world.resource::<WallClock>().now();
    let end = placing
        .lasting
        .map(|lasting| UnixMillis(placed.0 + lasting.as_millis() as u64));
    let tag = WidgetGadget {
        owner: uid,
        scene: presence.scene_id,
        pos: placing.pos,
        placed,
        end,
        source: placing.source,
    };

    world.entity_mut(entity).insert(tag);
    start_lifetime(world, entity, placing.source, placing.lasting);
    if placing.source == Source::Creator {
        notify_gadget_data(world, uid, gadget);
    }

    Ok(())
}

/// A creator's gadget is swept for distance, a placed one dies at its lasting time.
fn start_lifetime(world: &mut World, entity: Entity, source: Source, lasting: Option<Duration>) {
    match (source, lasting) {
        (Source::Creator, _) => {
            let every = Repeat::Every(DISTANCE_SWEEP);
            start_timer(world, entity, DISTANCE_SWEEP, every, sweep_far_away);
        }
        (Source::Placed | Source::Bonfire, Some(lasting)) => end_after(world, entity, lasting),
        _ => {}
    }
}

fn end_after(world: &mut World, entity: Entity, delay: Duration) {
    start_timer(world, entity, delay, Repeat::Once, lasting_ended);
}

fn start_timer(
    world: &mut World,
    entity: Entity,
    delay: Duration,
    repeat: Repeat,
    callback: TimerFn,
) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay,
        repeat,
        owner: entity,
        callback,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        debug!("widget gadget timer not scheduled: {error}");
    }
}

/// Retracts a placed gadget past its lasting time.
fn lasting_ended(world: &mut World, fired: Fired) {
    let Some(placed) = world.get::<WidgetGadget>(fired.owner).copied() else {
        return;
    };

    retract_entity(world, fired.owner, end_vision(placed.source));
}

/// Retracts one creator gadget that is far away.
///
/// A creator with no current avatar spares it.
fn sweep_far_away(world: &mut World, fired: Fired) {
    let gadget = fired.owner;
    let Some(placed) = world.get::<WidgetGadget>(gadget).copied() else {
        return;
    };

    let found = (gadget_row(world, gadget), standing(world, placed.owner));
    let (Some(row), Some(at)) = found else {
        return;
    };

    if far_away(&row, &placed, at) {
        retract_entity(world, gadget, DIE);
    }
}

/// Another scene, or past the row's destroy distance.
fn far_away(row: &WidgetGadgetRow, placed: &WidgetGadget, at: Standing) -> bool {
    let beyond = placed.pos.distance(at.pos) > row.distance_destroy_distance;
    row.is_distance_destroy && (placed.scene != at.scene || beyond)
}

/// The same scene, within the row's combat distance.
fn near_combat(row: &WidgetGadgetRow, placed: &WidgetGadget, at: Standing) -> bool {
    let within = placed.pos.distance(at.pos) <= row.combat_destroy_distance;
    row.is_combat_destroy && placed.scene == at.scene && within
}

/// A bonfire leaves with `MISS`, and every other placed gadget dies.
fn end_vision(source: Source) -> VisionContext {
    if source == Source::Bonfire { MISS } else { DIE }
}

/// Whether a bonfire of this world stands within reach of the fighter.
fn bonfire_near_fight(reach: f32, placed: &WidgetGadget, at: Standing) -> bool {
    let within = placed.pos.distance(at.pos) < reach;
    placed.source == Source::Bonfire && placed.scene == at.scene && within
}

/// Handles each player whose current avatar just started fighting.
fn destroy_near_fights(world: &mut World, fighting: &mut QueryState<Entity, Added<InCombat>>) {
    let fighters: Vec<Entity> = fighting.iter(world).collect();
    if fighters.is_empty() {
        return;
    }

    let mut players = world.query::<(Entity, &PlayerUid)>();
    let players: Vec<(Entity, Uid)> = players
        .iter(world)
        .map(|(player, uid)| (player, uid.0))
        .collect();
    for (player, uid) in players {
        let current = current_avatar(world, player);
        if current.is_some_and(|avatar| fighters.contains(&avatar)) {
            destroy_combat_nearby(world, uid);
            remove_nearby_bonfires(world, uid);
            miracle_ring::on_enter_combat(world, player, uid);
        }
    }
}

/// Retracts the player's creator gadgets near their fighting avatar.
fn destroy_combat_nearby(world: &mut World, uid: Uid) {
    let Some(at) = standing(world, uid) else {
        return;
    };

    let creator = owned(world, uid)
        .into_iter()
        .filter(|(_, placed)| placed.source == Source::Creator);
    let nearby: Vec<Entity> = creator
        .filter(|(entity, placed)| {
            gadget_row(world, *entity).is_some_and(|row| near_combat(&row, placed, at))
        })
        .map(|(entity, _)| entity)
        .collect();
    for entity in nearby {
        retract_entity(world, entity, DIE);
    }
}

/// Retracts every bonfire of this world near the fighter.
fn remove_nearby_bonfires(world: &mut World, uid: Uid) {
    let data = world.resource::<GameData>().0.clone();
    let Some(reach) = kind::bonfire(data.widget()).map(|row| row.combat_destroy_distance) else {
        return;
    };

    // Measured from the avatar only: `InCombat` doesn't name the monster that started the fight.
    let Some(at) = standing(world, uid) else {
        return;
    };

    let bonfires = all_widget_gadgets(world).into_iter();
    let nearby: Vec<Entity> = bonfires
        .filter(|(_, placed)| bonfire_near_fight(reach, placed, at))
        .map(|(entity, _)| entity)
        .collect();
    for entity in nearby {
        debug!("bonfire {entity:?} destroyed as {uid} entered combat");
        retract_entity(world, entity, MISS);
    }
}

fn standing(world: &World, uid: Uid) -> Option<Standing> {
    let player = world.resource::<PlayerIndex>().get(uid)?;
    let scene = world.get::<ScenePresence>(player)?.scene_id;
    let pos = avatar_pos(world, player)?;

    Some(Standing { scene, pos })
}

fn gadget_row(world: &World, entity: Entity) -> Option<WidgetGadgetRow> {
    let gadget = gadget_of(world, entity)?;
    world
        .resource::<GameData>()
        .0
        .widget()
        .gadget(gadget)
        .copied()
}

/// In the own world, gives the scene's anchors their gadget back on arrival.
fn respawn_anchor_gadgets(world: &mut World, event: &TransferFinished) {
    let uid = event.uid;
    if world.resource::<WorldState>().owner != uid {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(gadget) = anchor_config(&data).and_then(|config| config.gadget) else {
        return;
    };

    let anchors = world
        .get::<WidgetState>(player)
        .map(|state| state.anchors.clone())
        .unwrap_or_default();
    let with_gadget = anchors_with_gadget(&owned(world, uid), event.scene_id);
    for anchor in missing_anchors(&anchors, event.scene_id, &with_gadget) {
        let placing = Placing {
            gadget,
            pos: anchor.pos,
            rot: anchor.rot,
            lasting: None,
            source: Source::Anchor(anchor.id),
        };
        if let Err(retcode) = spawn(world, player, uid, placing) {
            debug!(
                "anchor point {} gadget for {uid} not respawned: {retcode:?}",
                anchor.id
            );
        }
    }
}

/// The anchor ids whose gadget stands in `scene`.
fn anchors_with_gadget(placed: &[(Entity, WidgetGadget)], scene: SceneId) -> Vec<u32> {
    let anchor_in_scene = |placed: &WidgetGadget| match placed.source {
        Source::Anchor(id) if placed.scene == scene => Some(id),
        _ => None,
    };
    placed
        .iter()
        .filter_map(|(_, placed)| anchor_in_scene(placed))
        .collect()
}

/// The anchors that still lack a gadget.
///
/// One whose gadget stands is skipped.
fn missing_anchors(
    anchors: &[AnchorPoint],
    scene: SceneId,
    with_gadget: &[u32],
) -> Vec<AnchorPoint> {
    anchors
        .iter()
        .filter(|anchor| anchor.scene == scene && !with_gadget.contains(&anchor.id))
        .copied()
        .collect()
}

/// The expiry timer dropped anchors, so their gadgets go too.
fn anchors_expired(world: &mut World, event: &AnchorPointsExpired) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        drop_orphaned_anchor_gadgets(world, player, event.uid);
    }
}

/// Sends every creator gadget, right after `AllWidgetDataNotify`.
fn notify_all_gadget_data(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let creator = owned(world, uid)
        .into_iter()
        .filter(|(_, placed)| placed.source == Source::Creator);
    let gadgets: Vec<(GadgetId, u32)> = creator
        .filter_map(|(entity, _)| {
            let entity_id = world.get::<InScene>(entity)?.id.raw();
            Some((gadget_of(world, entity)?, entity_id))
        })
        .collect();
    let notify = WidgetGadgetAllDataNotify {
        widget_gadget_data: gadget_data_by_id(&gadgets),
        ..WidgetGadgetAllDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

/// One entry per gadget id with its entity ids.
fn gadget_data_by_id(gadgets: &[(GadgetId, u32)]) -> Vec<WidgetGadgetData> {
    let mut by_id: BTreeMap<GadgetId, Vec<u32>> = BTreeMap::new();
    for &(gadget, entity_id) in gadgets {
        by_id.entry(gadget).or_default().push(entity_id);
    }

    by_id
        .into_iter()
        .map(|(gadget, entity_ids)| WidgetGadgetData {
            gadget_id: gadget.0,
            gadget_entity_id_list: entity_ids,
            ..WidgetGadgetData::default()
        })
        .collect()
}

/// Despawns with the vision, then sends a creator's destroy notify and gadget list.
fn retract_entity(world: &mut World, entity: Entity, vision: VisionContext) {
    let Some(placed) = world.get::<WidgetGadget>(entity).copied() else {
        return;
    };

    let gadget = gadget_of(world, entity);
    let entity_id = world.get::<InScene>(entity).map(|at| at.id.raw());

    despawn_entities(world, &[entity], vision);
    if placed.source != Source::Creator {
        return;
    }

    if let Some(entity_id) = entity_id {
        let destroyed =
            WidgetGadgetDestroyNotify { entity_id, ..WidgetGadgetDestroyNotify::default() };
        send(world, Recipient::Player(placed.owner), destroyed);
    }

    if let Some(gadget) = gadget {
        notify_gadget_data(world, placed.owner, gadget);
    }
}

/// An anchor gone from the player's list takes its gadget.
fn drop_orphaned_anchor_gadgets(world: &mut World, player: Entity, uid: Uid) {
    let live: Vec<u32> = world
        .get::<WidgetState>(player)
        .map(|state| state.anchors.iter().map(|anchor| anchor.id).collect())
        .unwrap_or_default();
    let placed = owned(world, uid);
    for entity in orphaned(&live, &placed) {
        retract_entity(world, entity, MISS);
    }
}

fn orphaned(live: &[u32], placed: &[(Entity, WidgetGadget)]) -> Vec<Entity> {
    let gone = |source| matches!(source, Source::Anchor(id) if !live.contains(&id));
    placed
        .iter()
        .filter(|(_, at)| gone(at.source))
        .map(|(entity, _)| *entity)
        .collect()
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

/// In entity id order, so the gadget lists sent never follow the archetype layout.
fn all_widget_gadgets(world: &mut World) -> Vec<(Entity, WidgetGadget)> {
    let mut placed = world.query::<(Entity, &WidgetGadget)>();
    let mut placed: Vec<(Entity, WidgetGadget)> = placed
        .iter(world)
        .map(|(entity, at)| (entity, *at))
        .collect();
    placed.sort_unstable_by_key(|(entity, _)| entity_id_order(world, *entity));

    placed
}

fn owned(world: &mut World, uid: Uid) -> Vec<(Entity, WidgetGadget)> {
    let mut all = all_widget_gadgets(world);
    all.retain(|(_, placed)| placed.owner == uid);

    all
}

/// The player's creator gadgets of one id.
fn owned_of(world: &mut World, uid: Uid, gadget: GadgetId) -> Vec<(Entity, WidgetGadget)> {
    let mut own = owned(world, uid);
    own.retain(|(entity, placed)| {
        placed.source == Source::Creator && gadget_of(world, *entity) == Some(gadget)
    });

    own
}

/// Only gadgets a creator made can be retracted.
fn creator_gadget(world: &mut World, uid: Uid, entity_id: u32) -> Option<Entity> {
    let own = owned(world, uid);
    let found = own.into_iter().find(|(entity, placed)| {
        placed.source == Source::Creator
            && world
                .get::<InScene>(*entity)
                .is_some_and(|at| at.id.raw() == entity_id)
    });

    found.map(|(entity, _)| entity)
}

/// The first placed, spawn order breaking a tie.
fn oldest(placed: &[(Entity, WidgetGadget)]) -> Option<Entity> {
    placed
        .iter()
        .min_by_key(|(entity, at)| (at.placed, entity.index()))
        .map(|(entity, _)| *entity)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_proto::game::{ActionReasonType, Vector};
    use open_shen_resources::{
        AvatarTables, CdGroupRow, ItemTables, MaterialRow, ResourcePack, Table, WeaponTables,
        WidgetOccupyTag, WidgetRow, WidgetTables,
    };
    use open_shen_types::{ClientSeq, ItemCount, ItemId, ItemType};
    use open_shen_world_scene::world::WorldMode;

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

    const BUILDER_CAPS: Caps = Caps { in_scene: 5, by_player: 1 };

    const LYRE: ItemId = ItemId(220025);
    const LYRE_GROUP: u32 = 9;

    fn gadget(source: Source) -> WidgetGadget {
        WidgetGadget {
            owner: Uid(10001),
            scene: SceneId(3),
            pos: AVATAR,
            placed: UnixMillis(1_000),
            end: None,
            source,
        }
    }

    fn standing_at(pos: Vec3) -> Standing {
        Standing { scene: SceneId(3), pos }
    }

    fn anchor(id: u32, scene: SceneId) -> AnchorPoint {
        AnchorPoint {
            id,
            scene,
            pos: AVATAR,
            rot: Vec3::default(),
            end: UnixMillis(1_000),
        }
    }

    fn building() -> Building {
        Building {
            avatar: Some(AVATAR),
            home: false,
            reach: 50.0,
            owned: 0,
            in_scene: 0,
        }
    }

    fn alone() -> Placement {
        Placement {
            owned: 0,
            avatar: Some(AVATAR),
            fighting: Vec::new(),
        }
    }

    fn lyre_pack() -> ResourcePack {
        let lyre = WidgetRow {
            material: LYRE,
            type_name: "ConfigWidgetToyInstrument".to_owned(),
            tags: vec![WidgetOccupyTag::ActionPanel],
            cd_group: LYRE_GROUP,
            ..WidgetRow::default()
        };

        let mut widgets: WidgetTables = [lyre].into_iter().collect();
        let group = CdGroupRow {
            success_s: 10.0,
            fail_s: 0.0,
            is_under_time_scale: false,
        };

        widgets.cd_groups.insert(LYRE_GROUP, group);

        let material = MaterialRow {
            id: LYRE,
            item_type: ItemType::Material,
            stack_limit: 1,
            ..MaterialRow::default()
        };

        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_avatar(AvatarTables::default());
        pack.set_weapon(WeaponTables::default());
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![material]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_widget(widgets);

        pack
    }

    /// The owner holding the lyre in its quick-use slot.
    fn lyre_player() -> (World, Entity) {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_feature_widget::PLUGIN);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: Uid(10001),
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(lyre_pack()),
            now: UnixMillis(1_795_003_200_000),
        };

        let mut world = registry.new_world(&init, &|_| {}).world;
        let root = world.spawn_empty().id();
        world.insert_resource(WorldState {
            owner: Uid(10001),
            mode: WorldMode::Single,
            main_scene: Some(SceneId(3)),
            root,
            owner_pause: ClockState::Running,
        });

        let save = SaveEnvelope::default();
        let player = registry
            .restore_player(&mut world, Uid(10001), &save, WorldRole::Owner)
            .unwrap();
        let lyre = ItemCount { item: LYRE, count: 1 };
        let reason = ActionReason::new(ActionReasonType::GM);
        item::grant(&mut world, player, &[lyre], reason);
        let slots = WidgetSlots { quick_use: Some(LYRE), ..WidgetSlots::default() };
        world.entity_mut(player).insert(slots);

        (world, player)
    }

    fn send_quick_use(world: &mut World, player: Entity, req: QuickUseWidgetReq) -> i32 {
        let ctx = HandlerCtx {
            uid: Uid(10001),
            player,
            client_seq: ClientSeq(1),
            sent_ms: None,
        };

        on_quick_use(world, &ctx, req).retcode
    }

    #[test]
    fn a_forced_quick_use_skips_the_cooldown_only_for_a_holder_of_the_testing_node() {
        let (mut world, player) = lyre_player();
        let forced = QuickUseWidgetReq {
            is_force_ignore_cd: true,
            ..QuickUseWidgetReq::default()
        };

        let first = send_quick_use(&mut world, player, QuickUseWidgetReq::default());

        let plain = send_quick_use(&mut world, player, forced.clone());

        let tester = PermissionSet::parse("testing.widget.ignore_cd").unwrap();
        world.entity_mut(player).insert(Grants(tester));

        let testing = send_quick_use(&mut world, player, forced);

        assert_eq!(first, Retcode::SUCC.0);
        assert_eq!(plain, Retcode::ITEM_IN_COOLDOWN.0);
        assert_eq!(testing, Retcode::SUCC.0);
    }

    #[test]
    fn a_non_finite_location_is_a_float_error() {
        let vector = |x| Some(Vector { x, ..Vector::default() });
        let fine = WidgetCreateLocationInfo {
            pos: vector(1.0),
            rot: None,
            ..WidgetCreateLocationInfo::default()
        };

        let broken = WidgetCreateLocationInfo { rot: vector(f32::NAN), ..fine.clone() };
        let endless = WidgetCreateLocationInfo { pos: vector(f32::INFINITY), ..fine.clone() };

        assert!(is_finite(&fine));
        assert!(!is_finite(&broken) && !is_finite(&endless));
    }

    #[test]
    fn the_creator_is_refused_in_a_dungeon_and_past_the_player_cap() {
        let full = Placement { owned: 1, ..alone() };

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
        let nowhere = Vec3::new(f32::NAN, 0.0, 0.0);
        let no_avatar = Placement { avatar: None, ..alone() };

        assert_eq!(refuse_create(&POT, &alone(), near), Ok(()));
        assert_eq!(
            refuse_create(&POT, &alone(), far),
            Err(Retcode::DISTANCE_LONG)
        );
        assert_eq!(
            refuse_create(&POT, &alone(), nowhere),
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

        let peaceful = WidgetGadgetRow { is_combat_destroy: false, ..POT };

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
            placed: UnixMillis(placed),
            ..gadget(Source::Creator)
        };

        let placed = [(second, at(2_000)), (first, at(1_000)), (third, at(1_000))];

        assert_eq!(oldest(&placed), Some(first));
        assert_eq!(oldest(&[]), None);
    }

    #[test]
    fn a_creator_location_is_float_checked_like_a_plain_one() {
        let location = WidgetCreateLocationInfo::default();
        let creator = WidgetCreatorInfo {
            location_info: Some(location.clone()),
            ..WidgetCreatorInfo::default()
        };

        let quick = |param| QuickUseWidgetReq { param, ..QuickUseWidgetReq::default() };
        let bag = |op_info| WidgetDoBagReq { op_info, ..WidgetDoBagReq::default() };
        use quick_use_widget_req::Param;
        use widget_do_bag_req::OpInfo;

        let quick_creator = quick(Some(Param::CreatorInfo(creator.clone())));
        let quick_plain = quick(Some(Param::LocationInfo(location.clone())));
        let bag_creator = bag(Some(OpInfo::WidgetCreatorInfo(creator)));
        let bag_plain = bag(Some(OpInfo::LocationInfo(location.clone())));

        assert_eq!(quick_use_location(&quick_creator), Some(&location));
        assert_eq!(quick_use_location(&quick_plain), Some(&location));
        assert_eq!(quick_use_location(&quick(None)), None);
        assert_eq!(bag_location(&bag_creator), Some(&location));
        assert_eq!(bag_location(&bag_plain), Some(&location));
        assert_eq!(bag_location(&bag(None)), None);
    }

    #[test]
    fn the_avatar_is_checked_before_the_home_scene() {
        let home = Building { home: true, ..building() };
        let nobody_home = Building { avatar: None, ..home };
        let builder = WidgetKind::GadgetBuilder;

        assert_eq!(
            refuse_spawn(builder, &nobody_home, AVATAR, BUILDER_CAPS),
            Err(Retcode::AVATAR_NOT_ON_SCENE)
        );
        assert_eq!(
            refuse_spawn(WidgetKind::Bonfire, &home, AVATAR, BUILDER_CAPS),
            Err(Retcode::CANT_USE_WIDGET_IN_HOME_SCENE)
        );
    }

    #[test]
    fn a_gadget_builder_is_refused_past_its_reach_and_caps_and_retracts_nothing() {
        let builder = WidgetKind::GadgetBuilder;
        let far = AVATAR + Vec3::new(51.0, 0.0, 0.0);
        let nowhere = Vec3::new(f32::NAN, 0.0, 0.0);
        let mine_placed = Building { owned: 1, in_scene: 1, ..building() };
        let scene_full = Building { in_scene: 5, ..building() };
        let refuse = |at: &Building, pos| refuse_spawn(builder, at, pos, BUILDER_CAPS);

        assert_eq!(refuse(&building(), AVATAR), Ok(()));
        assert_eq!(refuse(&building(), far), Err(Retcode::DISTANCE_LONG));
        assert_eq!(refuse(&building(), nowhere), Err(Retcode::DISTANCE_LONG));
        let exceeded = Err(Retcode::GADGET_BUILDER_EXCEED_MAX_COUNT);
        assert_eq!(refuse(&mine_placed, AVATAR), exceeded);
        assert_eq!(refuse(&scene_full, AVATAR), exceeded);
        assert_eq!(
            refuse_spawn(WidgetKind::Bonfire, &scene_full, far, BUILDER_CAPS),
            Ok(())
        );
    }

    #[test]
    fn a_remove_needs_the_own_world_and_a_teleport_reads_the_hosts_anchors() {
        let remove = AnchorOp::Remove;
        let teleport = AnchorOp::Teleport;
        let not_mine = Err(Retcode::NOT_IN_SELF_SCENE);

        assert_eq!(anchor_holder(remove, true, false), Ok(Holder::Requester));
        assert_eq!(anchor_holder(remove, false, false), not_mine);
        assert_eq!(anchor_holder(remove, true, true), not_mine);
        assert_eq!(
            anchor_holder(teleport, false, false),
            Ok(Holder::WorldOwner)
        );
        assert_eq!(anchor_holder(teleport, true, false), Ok(Holder::WorldOwner));
        assert_eq!(anchor_holder(teleport, false, true), Ok(Holder::Requester));
    }

    #[test]
    fn only_a_gadget_whose_anchor_is_gone_is_orphaned() {
        let mut world = World::new();
        let [kept, gone, created, placed] = [(); 4].map(|_| world.spawn_empty().id());
        let gadgets = [
            (kept, gadget(Source::Anchor(1))),
            (gone, gadget(Source::Anchor(2))),
            (created, gadget(Source::Creator)),
            (placed, gadget(Source::Placed)),
        ];

        assert_eq!(orphaned(&[1], &gadgets), [gone]);
        assert_eq!(orphaned(&[1, 2], &gadgets), []);
    }

    #[test]
    fn a_creator_gadget_in_another_scene_or_too_far_is_destroyed() {
        let teapot = gadget(Source::Creator);
        let near = standing_at(AVATAR + Vec3::new(80.0, 0.0, 0.0));
        let far = standing_at(AVATAR + Vec3::new(0.0, 0.0, 81.0));
        let elsewhere = Standing { scene: SceneId(4), ..near };
        let kept_anywhere = WidgetGadgetRow { is_distance_destroy: false, ..POT };

        assert!(!far_away(&POT, &teapot, near));
        assert!(far_away(&POT, &teapot, far));
        assert!(far_away(&POT, &teapot, elsewhere));
        assert!(!far_away(&kept_anywhere, &teapot, far));
        assert!(!far_away(&kept_anywhere, &teapot, elsewhere));
    }

    #[test]
    fn a_fight_within_reach_destroys_a_combat_destroyed_gadget() {
        let teapot = gadget(Source::Creator);
        let within = standing_at(AVATAR + Vec3::new(40.0, 0.0, 0.0));
        let beyond = standing_at(AVATAR + Vec3::new(0.0, 41.0, 0.0));
        let elsewhere = Standing { scene: SceneId(4), ..within };
        let peaceful = WidgetGadgetRow { is_combat_destroy: false, ..POT };

        assert!(near_combat(&POT, &teapot, within));
        assert!(!near_combat(&POT, &teapot, beyond));
        assert!(!near_combat(&POT, &teapot, elsewhere));
        assert!(!near_combat(&peaceful, &teapot, within));
    }

    #[test]
    fn a_fight_closer_than_the_bonfire_reach_takes_the_bonfire() {
        let bonfire = gadget(Source::Bonfire);
        let builder = gadget(Source::Placed);
        let within = standing_at(AVATAR + Vec3::new(39.0, 0.0, 0.0));
        let at_reach = standing_at(AVATAR + Vec3::new(0.0, 40.0, 0.0));
        let elsewhere = Standing { scene: SceneId(4), ..within };

        assert!(bonfire_near_fight(40.0, &bonfire, within));
        assert!(!bonfire_near_fight(40.0, &bonfire, at_reach));
        assert!(!bonfire_near_fight(40.0, &bonfire, elsewhere));
        assert!(!bonfire_near_fight(40.0, &builder, within));
    }

    #[test]
    fn a_bonfire_leaves_with_miss_and_a_builder_gadget_dies() {
        assert_eq!(end_vision(Source::Bonfire).kind, VisionType::MISS);
        assert_eq!(end_vision(Source::Placed).kind, VisionType::DIE);
    }

    #[test]
    fn only_the_entered_scenes_anchors_without_a_gadget_respawn() {
        let mut world = World::new();
        let [kept, other_scene, created] = [(); 3].map(|_| world.spawn_empty().id());
        let in_scene_4 = WidgetGadget { scene: SceneId(4), ..gadget(Source::Anchor(3)) };
        let placed = [
            (kept, gadget(Source::Anchor(1))),
            (other_scene, in_scene_4),
            (created, gadget(Source::Creator)),
        ];
        let anchors = [
            anchor(1, SceneId(3)),
            anchor(2, SceneId(3)),
            anchor(3, SceneId(3)),
            anchor(4, SceneId(4)),
        ];

        let with_gadget = anchors_with_gadget(&placed, SceneId(3));
        let missing = missing_anchors(&anchors, SceneId(3), &with_gadget);

        assert_eq!(with_gadget, [1]);
        assert_eq!(missing, [anchor(2, SceneId(3)), anchor(3, SceneId(3))]);
    }

    #[test]
    fn the_login_lists_the_creator_gadgets_by_gadget_id() {
        let pot = GadgetId(70500025);
        let boat = GadgetId(70291056);
        let gadgets = [(pot, 11), (boat, 12), (pot, 13)];
        let data = |gadget: GadgetId, entity_ids: Vec<u32>| WidgetGadgetData {
            gadget_id: gadget.0,
            gadget_entity_id_list: entity_ids,
            ..WidgetGadgetData::default()
        };

        assert_eq!(
            gadget_data_by_id(&gadgets),
            [data(boat, vec![12]), data(pot, vec![11, 13])]
        );
        assert!(gadget_data_by_id(&[]).is_empty());
    }
}
