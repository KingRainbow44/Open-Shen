//! Using a widget: the player-side checks, `WidgetUsePlan` and the `WidgetEffect` the seam runs.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, Cost, CostToken};
use open_shen_proto::game::{
    ActionReasonType, QuickUseWidgetReq, WidgetCreateLocationInfo, WidgetCreatorInfo,
    WidgetCreatorOpType, WidgetDoBagReq, quick_use_widget_req, widget_do_bag_req,
};
use open_shen_resources::{ResourcePack, ServerBuffType};
use open_shen_types::{GadgetId, ItemCount, ItemId, PermissionSet, Retcode, SceneId, Vec3};

use crate::config::{AbilityScope, CdGroupId, ConsumeMode, WidgetConfig};
use crate::cooldown::{self, Cooldowns, UseOutcome};
use crate::kind::WidgetKind;
use crate::report;
use crate::slot::{WidgetSlots, check_usable};
use crate::state::WidgetState;
use crate::widgets::sorush::SorushAsk;
use crate::widgets::{anchor, attach_group, light_stone};

/// What a successful use asks the world for.
///
/// The seam runs it after `apply_use`.
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetEffect {
    None,
    SpawnGadget {
        gadget: GadgetId,
        pos: Vec3,
        rot: Vec3,
        lasting: Option<Duration>,
        max_in_scene: u32,
        max_by_player: u32,
        /// The anchor point the gadget stands for, filled by `apply_use` once the anchor is placed.
        anchor: Option<u32>,
    },
    FindGatherPoint {
        material: ItemId,
    },
    FindSkyCrystal {
        material: ItemId,
    },
    DetectNearby {
        material: ItemId,
        gadget: Option<GadgetId>,
        /// What the 7.2 client's own detection found, where `None` leaves the group to the script.
        found: Option<bool>,
    },
    DetectTreasureSpots {
        material: ItemId,
    },
    MarkTargets {
        material: ItemId,
    },
    ScanEntity {
        entity_id: u32,
    },
    /// To the current avatar, which the seam picks.
    AttachAbility {
        group: String,
        scope: AbilityScope,
    },
    DetachAbility {
        group: String,
        scope: AbilityScope,
    },
    AddAvatarBuff {
        buff: u32,
    },
    AddTeamBuff {
        buff: u32,
    },
    Transfer {
        scene: SceneId,
        pos: Vec3,
        rot: Vec3,
    },
    CreateGadget {
        gadget: GadgetId,
        pos: Vec3,
        rot: Vec3,
        retract: Retract,
    },
    /// A vehicle for the player alone, seated at once.
    BoardVehicle {
        gadget: GadgetId,
        pos: Vec3,
        rot: Vec3,
    },
    /// The Crystalfly Trap, which the seam puts in place of an unfed one.
    PlaceWispCage {
        gadget: GadgetId,
        pos: Vec3,
        rot: Vec3,
    },
    /// The client's entity id, which the seam checks names the player's own widget gadget.
    RetractGadget {
        entity_id: u32,
    },
    /// On the scene's team entity, as a server global value.
    SetTeamGlobalValue {
        key: String,
        value: f32,
    },
}

/// What a gadget creator retracts before it creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retract {
    /// The player's oldest gadget of the same id.
    Oldest,
    Nothing,
}

/// `WidgetCreatorOpType`, where a create happens on 0, which the proto names `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatorOp {
    Create,
    Retract,
    RetractAndCreate,
}

impl CreatorOp {
    pub const fn from_client(op: WidgetCreatorOpType) -> Option<Self> {
        match op {
            WidgetCreatorOpType::NONE => Some(Self::Create),
            WidgetCreatorOpType::RETRACT => Some(Self::Retract),
            WidgetCreatorOpType::RETRACT_AND_CREATE => Some(Self::RetractAndCreate),
            _ => None,
        }
    }
}

/// The request's oneof, the same for a quick use and a bag use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UseParam {
    None,
    Location {
        pos: Vec3,
        rot: Vec3,
    },
    Camera {
        entity_id: u32,
    },
    Creator {
        op: CreatorOp,
        entity_id: u32,
        pos: Vec3,
        rot: Vec3,
    },
    /// The 7.2 client's own detection: whether it listed any config.
    ClientDetection {
        found: bool,
    },
    Sorush(SorushAsk),
    Other,
}

impl UseParam {
    pub fn of_quick_use(req: &QuickUseWidgetReq) -> Self {
        use quick_use_widget_req::Param;
        match &req.param {
            None => Self::None,
            Some(Param::LocationInfo(location)) => location_of(location),
            Some(Param::CameraInfo(camera)) => Self::Camera { entity_id: camera.target_entity_id },
            Some(Param::CreatorInfo(creator)) => creator_of(creator),
            Some(Param::ClientDetectorInfo(info)) => {
                Self::ClientDetection { found: !info.config_id_list.is_empty() }
            }
            Some(Param::SorushInfo(_)) => SorushAsk::of(req).map_or(Self::Other, Self::Sorush),
            Some(_) => Self::Other,
        }
    }

    pub fn of_bag(req: &WidgetDoBagReq) -> Self {
        use widget_do_bag_req::OpInfo;
        match &req.op_info {
            None => Self::None,
            Some(OpInfo::LocationInfo(location)) => location_of(location),
            Some(OpInfo::WidgetCreatorInfo(creator)) => creator_of(creator),
        }
    }
}

fn location_of(location: &WidgetCreateLocationInfo) -> UseParam {
    let (pos, rot) = pos_rot(location);
    UseParam::Location { pos, rot }
}

fn creator_of(creator: &WidgetCreatorInfo) -> UseParam {
    let Some(op) = CreatorOp::from_client(creator.op_type) else {
        return UseParam::Other;
    };
    let location = creator.location_info.as_ref();
    let (pos, rot) = location.map(pos_rot).unwrap_or_default();
    UseParam::Creator { op, entity_id: creator.entity_id, pos, rot }
}

fn pos_rot(location: &WidgetCreateLocationInfo) -> (Vec3, Vec3) {
    let read = |vector: &Option<_>| vector.as_ref().map(from_vector).unwrap_or_default();
    (read(&location.pos), read(&location.rot))
}

/// What the seam knows and this crate does not: the scene, the current avatar, the permissions.
#[derive(Clone, Copy, Debug)]
pub struct UseContext<'a> {
    pub scene: SceneId,
    pub avatar_pos: Vec3,
    pub avatar_rot: Vec3,
    /// The player's own big world, never a home.
    pub in_own_world: bool,
    pub permissions: &'a PermissionSet,
}

#[derive(Debug)]
pub struct WidgetUsePlan {
    pub material: ItemId,
    pub kind: WidgetKind,
    pub group: CdGroupId,
    pub effect: WidgetEffect,
    pub(crate) cost: Option<CostToken>,
    anchor: Option<AnchorPlacement>,
    starts_group: bool,
}

#[derive(Clone, Debug)]
struct AnchorPlacement {
    config: WidgetConfig,
    scene: SceneId,
    pos: Vec3,
    rot: Vec3,
}

/// The quick use request of the slotted widget.
pub fn check_quick_use(
    world: &World,
    player: Entity,
    req: &QuickUseWidgetReq,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let slots = world.get::<WidgetSlots>(player);
    let material = slots
        .and_then(|slots| slots.quick_use)
        .ok_or(Retcode::WIDGET_NOT_SET_QUICK_USE)?;
    let config = check_usable(world, player, &data, material)?;
    let ignore_cd = cooldown::may_ignore(req.is_force_ignore_cd, cx.permissions);

    let param = UseParam::of_quick_use(req);

    check_use(world, player, &data, config, param, ignore_cd, cx)
}

/// The widget do-bag request.
///
/// Every other kind's do-bag use answers `FAIL`.
pub fn check_bag_use(
    world: &World,
    player: Entity,
    req: &WidgetDoBagReq,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let material = ItemId(req.material_id);
    WidgetConfig::find(&data, material).ok_or(Retcode::FAIL)?;

    let config = check_usable(world, player, &data, material)?;
    let kind = config.kind.ok_or(Retcode::INVALID_WIDGET_MATERIAL_ID)?;
    let used_from_the_bag = matches!(
        kind,
        WidgetKind::AnchorPoint
            | WidgetKind::Bonfire
            | WidgetKind::AddBuffToy
            | WidgetKind::GadgetCreator
            | WidgetKind::WispCage
    );
    if !used_from_the_bag {
        return Err(Retcode::FAIL);
    }

    let param = UseParam::of_bag(req);

    check_use(world, player, &data, config, param, false, cx)
}

fn check_use(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    config: WidgetConfig,
    param: UseParam,
    ignore_cd: bool,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let material = config.material;
    let kind = config.kind.ok_or(Retcode::INVALID_WIDGET_MATERIAL_ID)?;

    if kind == WidgetKind::AnchorPoint {
        return check_anchor_use(world, player, data, material, cx);
    }

    // The group is checked only before a create.
    let retract_only = matches!(param, UseParam::Creator { op: CreatorOp::Retract, .. });
    let group = match kind {
        WidgetKind::LightStone => {
            light_stone::cd_group(&config, light_stone::level(world, player, &config))
        }
        _ => config.group,
    };

    if !ignore_cd && !retract_only {
        check_group(world, player, group)?;
    }

    if kind == WidgetKind::ClientCollector && report::points(world, player, material) == 0 {
        return Err(Retcode::WIDGET_CLIENT_COLLECTOR_NEED_POINTS);
    }

    let attached = attach_group::is_attached(world, player, material);
    let effect = effect_of(data, kind, &config, param, attached)?;
    let cost = check_consume(world, player, &config, kind)?;
    let starts_group = kind.starts_group(&config, retract_only);

    Ok(WidgetUsePlan {
        material,
        kind,
        group,
        effect,
        cost,
        anchor: None,
        starts_group,
    })
}

pub fn check_group(world: &World, player: Entity, group: CdGroupId) -> Result<(), Retcode> {
    let tables = world.resource::<GameData>().0.widget();
    let now = cooldown::now_of(world, player, tables, group);
    let cooldowns = world.get::<Cooldowns>(player).cloned().unwrap_or_default();

    cooldown::check(&cooldowns, tables, group, now)
}

impl WidgetKind {
    /// Whether using the widget starts its cooldown group right away.
    fn starts_group(self, config: &WidgetConfig, retract_only: bool) -> bool {
        match self {
            Self::ThunderBirdFeather | Self::UseAttachAbilityTrigger | Self::QuickHitTree => {
                config.group.0 != 0
            }
            _ if self.toggles_ability_group() => !config.cd_after_trigger,
            // `apply_use` starts it from a 7.2 detection, else `SetClientDetectorCoolDownResult`.
            Self::ClientDetector => false,
            // `seeker::finish_use` starts it once the seam has searched the world.
            Self::Seeker => false,
            _ => !retract_only,
        }
    }
}

/// The first anchor row, no group cooldown, the avatar's place.
fn check_anchor_use(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    material: ItemId,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let config = anchor::anchor_config(data).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    if !cx.in_own_world {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let state = world
        .get::<WidgetState>(player)
        .cloned()
        .unwrap_or_default();
    let now = world.resource::<WallClock>().now();
    anchor::check_place(&state, &config, cx.scene, now)?;

    let kind = WidgetKind::AnchorPoint;
    let cost = check_consume(world, player, &config, kind)?;
    let effect = WidgetEffect::SpawnGadget {
        gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
        pos: cx.avatar_pos,
        rot: cx.avatar_rot,
        lasting: config.lasting,
        max_in_scene: config.max_in_scene,
        max_by_player: config.max_by_player,
        anchor: None,
    };

    let group = config.group;
    let anchor = AnchorPlacement {
        config,
        scene: cx.scene,
        pos: cx.avatar_pos,
        rot: cx.avatar_rot,
    };

    Ok(WidgetUsePlan {
        material,
        kind,
        group,
        effect,
        cost,
        anchor: Some(anchor),
        starts_group: false,
    })
}

/// The effect a kind's use asks for.
///
/// A param of the wrong shape is `QUICK_USE_REQ_PARAM_ERROR`.
pub fn effect_of(
    data: &ResourcePack,
    kind: WidgetKind,
    config: &WidgetConfig,
    param: UseParam,
    attached: bool,
) -> Result<WidgetEffect, Retcode> {
    let material = config.material;
    let effect = match (kind, param) {
        (WidgetKind::Activity, _) => return Err(Retcode::WIDGET_NOT_ACTIVE),
        // Placed at the avatar, never at the request's location: see `check_anchor_use`.
        (WidgetKind::AnchorPoint, _) => return Err(Retcode::FAIL),
        (WidgetKind::GadgetBuilder | WidgetKind::Bonfire, UseParam::Location { pos, rot }) => {
            WidgetEffect::SpawnGadget {
                gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
                pos,
                rot,
                lasting: config.lasting,
                max_in_scene: config.max_in_scene,
                max_by_player: config.max_by_player,
                anchor: None,
            }
        }
        (WidgetKind::GadgetBuilder | WidgetKind::Bonfire, _) => {
            return Err(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR);
        }
        (WidgetKind::Camera, UseParam::Camera { entity_id }) => {
            WidgetEffect::ScanEntity { entity_id }
        }
        (WidgetKind::Camera, _) => return Err(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR),
        (
            WidgetKind::OpenPage
            | WidgetKind::ToyInstrument
            | WidgetKind::ToyCrystal
            | WidgetKind::QuickHitTree
            | WidgetKind::TakePhoto
            | WidgetKind::LunchBox
            | WidgetKind::ClientCollector,
            _,
        ) => WidgetEffect::None,
        (WidgetKind::AddBuffToy, _) => {
            let buff = config.buff.ok_or(Retcode::FAIL)?;
            let row = data.item().buffs.get(buff).ok_or(Retcode::FAIL)?;

            buff_effect(buff, row.server_buff_type)?
        }
        (WidgetKind::ClientDetector, UseParam::ClientDetection { found }) => {
            WidgetEffect::DetectNearby {
                material,
                gadget: config.gadget,
                found: Some(found),
            }
        }
        (WidgetKind::ClientDetector, _) => {
            WidgetEffect::DetectNearby { material, gadget: config.gadget, found: None }
        }
        (WidgetKind::GadgetCreator, UseParam::Creator { op, entity_id, pos, rot }) => {
            creator_effect(config, op, entity_id, pos, rot)?
        }
        (WidgetKind::WispCage, UseParam::Creator { op: CreatorOp::Create, pos, rot, .. }) => {
            WidgetEffect::PlaceWispCage {
                gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
                pos,
                rot,
            }
        }
        (WidgetKind::Sorush, UseParam::Sorush(SorushAsk::Board { pos, rot })) => {
            WidgetEffect::BoardVehicle {
                gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
                pos,
                rot,
            }
        }
        (WidgetKind::Sorush, _) => return Err(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR),
        (WidgetKind::OneoffGatherPointDetector, _) => WidgetEffect::FindGatherPoint { material },
        (WidgetKind::LightStone, _) => WidgetEffect::FindSkyCrystal { material },
        (WidgetKind::TreasureMapDetector, _) => WidgetEffect::DetectTreasureSpots { material },
        (WidgetKind::Seeker, _) => WidgetEffect::MarkTargets { material },
        (WidgetKind::AttachAbilityGroup | WidgetKind::CaptureAnimal, _) => {
            attach_group::toggle_effect(config, attached)
        }
        // Their group rides the quick-use slot, see `slot::ability_effect`.
        (WidgetKind::UseAttachAbilityTrigger | WidgetKind::ThunderBirdFeather, _) => {
            WidgetEffect::None
        }
        (
            WidgetKind::GadgetCreator
            | WidgetKind::AbilityGroupGenerator
            | WidgetKind::ScanCamera
            | WidgetKind::WeatherWizard
            | WidgetKind::Background
            | WidgetKind::FireworksLauncher
            | WidgetKind::WispCage,
            _,
        ) => return Err(Retcode::FAIL),
    };

    Ok(effect)
}

/// The buff's type picks the avatar or the team.
fn buff_effect(buff: u32, kind: ServerBuffType) -> Result<WidgetEffect, Retcode> {
    match kind {
        ServerBuffType::Avatar => Ok(WidgetEffect::AddAvatarBuff { buff }),
        ServerBuffType::Team => Ok(WidgetEffect::AddTeamBuff { buff }),
        ServerBuffType::None | ServerBuffType::Other => Err(Retcode::FAIL),
    }
}

/// A retract of entity 0 is refused.
fn creator_effect(
    config: &WidgetConfig,
    op: CreatorOp,
    entity_id: u32,
    pos: Vec3,
    rot: Vec3,
) -> Result<WidgetEffect, Retcode> {
    let retract = match op {
        CreatorOp::Retract if entity_id == 0 => return Err(Retcode::FAIL),
        CreatorOp::Retract => return Ok(WidgetEffect::RetractGadget { entity_id }),
        CreatorOp::Create => Retract::Nothing,
        CreatorOp::RetractAndCreate => Retract::Oldest,
    };

    Ok(WidgetEffect::CreateGadget {
        gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
        pos,
        rot,
        retract,
    })
}

fn check_consume(
    world: &World,
    player: Entity,
    config: &WidgetConfig,
    kind: WidgetKind,
) -> Result<Option<CostToken>, Retcode> {
    // The attach ability group's quick use pays nothing; a capture pays on the catch.
    if config.consume == ConsumeMode::Keep || kind.toggles_ability_group() {
        return Ok(None);
    }

    let cost = Cost(vec![ItemCount { item: config.material, count: 1 }]);
    let token = item::check_cost(world, player, &cost, reason_of(kind));

    token.map(Some).map_err(|retcode| Retcode(retcode.0))
}

/// The generated `USE_WIDGET_*` reasons.
///
/// Other kinds use `PLAYER_USE_ITEM`.
fn reason_of(kind: WidgetKind) -> ActionReasonType {
    match kind {
        WidgetKind::AnchorPoint => ActionReasonType::USE_WIDGET_ANCHOR_POINT,
        WidgetKind::Bonfire => ActionReasonType::USE_WIDGET_BONFIRE,
        WidgetKind::OneoffGatherPointDetector => {
            ActionReasonType::USE_WIDGET_ONEOFF_GATHER_POINT_DETECTOR
        }
        WidgetKind::ClientCollector => ActionReasonType::USE_WIDGET_CLIENT_COLLECTOR,
        WidgetKind::ClientDetector => ActionReasonType::USE_WIDGET_CLIENT_DETECTOR,
        WidgetKind::GadgetBuilder => ActionReasonType::USE_WIDGET_GADGET_BUILDER,
        WidgetKind::CaptureAnimal => ActionReasonType::USE_WIDGET_CAPTURE_ANIMAL,
        _ => ActionReasonType::PLAYER_USE_ITEM,
    }
}

/// Pays, toggles an attach group, starts the group if the kind does, returns the effect.
pub fn apply_use(world: &mut World, player: Entity, plan: WidgetUsePlan) -> WidgetEffect {
    let WidgetUsePlan {
        material,
        group,
        mut effect,
        cost,
        anchor,
        kind,
        starts_group,
    } = plan;

    if let Some(cost) = cost {
        item::pay(world, cost);
    }

    if kind.toggles_ability_group() {
        attach_group::toggle(world, player, material);
    }

    if starts_group {
        cooldown::start_and_notify(world, player, group, UseOutcome::Success);
    }

    if let WidgetEffect::DetectNearby { found: Some(found), .. } = effect {
        let outcome = if found {
            UseOutcome::Success
        } else {
            UseOutcome::Fail
        };
        cooldown::start_and_notify(world, player, group, outcome);
    }

    let now = world.resource::<WallClock>().now();
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    if kind == WidgetKind::Bonfire {
        state.last_bonfire_use = Some(now);
    }

    if kind == WidgetKind::ClientCollector {
        report::spend(&mut state, material);
    }

    if kind == WidgetKind::QuickHitTree {
        state.hit_tree_armed = true;
    }

    if let Some(at) = anchor {
        anchor::expire(&mut state, now);
        let placed = anchor::place(&mut state, &at.config, at.scene, at.pos, at.rot, now);
        if let WidgetEffect::SpawnGadget { anchor, .. } = &mut effect {
            *anchor = Some(placed.id);
        }

        anchor::notify(world, player);
        anchor::arm_expiry(world, player);
    }

    effect
}

/// A detection that found nothing restarts the group as a failure.
pub fn on_detect_failed(world: &mut World, player: Entity, material: ItemId) {
    let data = world.resource::<GameData>().0.clone();
    let Some(config) = WidgetConfig::find(&data, material) else {
        return;
    };
    cooldown::start_and_notify(world, player, config.group, UseOutcome::Fail);
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AnchorPointDataNotify, Vector, WidgetCameraInfo, WidgetClientDetectorInfo,
        WidgetCoolDownData, WidgetCoolDownNotify, WidgetSorushInfo, WidgetThunderBirdFeatherInfo,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::slot::active::{WidgetPlace, WidgetPlaceRead};
    use crate::testing::*;

    fn location(pos: Vec3) -> quick_use_widget_req::Param {
        quick_use_widget_req::Param::LocationInfo(WidgetCreateLocationInfo {
            pos: Some(to_vector(pos)),
            rot: Some(Vector::default()),
            ..WidgetCreateLocationInfo::default()
        })
    }

    fn quick(param: Option<quick_use_widget_req::Param>) -> QuickUseWidgetReq {
        QuickUseWidgetReq { param, ..QuickUseWidgetReq::default() }
    }

    const AVATAR_POS: Vec3 = Vec3::new(100.0, 200.0, 300.0);
    const AVATAR_ROT: Vec3 = Vec3::new(0.0, 90.0, 0.0);

    fn context(permissions: &PermissionSet) -> UseContext<'_> {
        UseContext {
            scene: SceneId(3),
            avatar_pos: AVATAR_POS,
            avatar_rot: AVATAR_ROT,
            in_own_world: true,
            permissions,
        }
    }

    fn check(harness: &Harness, req: &QuickUseWidgetReq) -> Result<WidgetUsePlan, Retcode> {
        let permissions = PermissionSet::empty();
        check_quick_use(&harness.world, harness.player, req, &context(&permissions))
    }

    fn bag(material: ItemId, at: Option<Vec3>) -> WidgetDoBagReq {
        let location = at.map(|pos| {
            widget_do_bag_req::OpInfo::LocationInfo(WidgetCreateLocationInfo {
                pos: Some(to_vector(pos)),
                ..WidgetCreateLocationInfo::default()
            })
        });
        WidgetDoBagReq {
            material_id: material.0,
            op_info: location,
            ..WidgetDoBagReq::default()
        }
    }

    fn creator(op: WidgetCreatorOpType, entity_id: u32, pos: Vec3) -> WidgetCreatorInfo {
        WidgetCreatorInfo {
            location_info: Some(WidgetCreateLocationInfo {
                pos: Some(to_vector(pos)),
                rot: Some(to_vector(AVATAR_ROT)),
                ..WidgetCreateLocationInfo::default()
            }),
            entity_id,
            op_type: op,
            ..WidgetCreatorInfo::default()
        }
    }

    fn bag_creator(op: WidgetCreatorOpType, entity_id: u32, pos: Vec3) -> WidgetDoBagReq {
        let info = creator(op, entity_id, pos);
        WidgetDoBagReq {
            material_id: ABODE.0,
            op_info: Some(widget_do_bag_req::OpInfo::WidgetCreatorInfo(info)),
            ..WidgetDoBagReq::default()
        }
    }

    fn check_bag(harness: &Harness, req: &WidgetDoBagReq) -> Result<WidgetUsePlan, Retcode> {
        let permissions = PermissionSet::empty();
        check_bag_use(&harness.world, harness.player, req, &context(&permissions))
    }

    #[test]
    fn calling_sorush_boards_her_at_the_named_place_and_starts_her_cooldown() {
        let mut harness = Harness::new();
        harness.world.insert_resource(WidgetPlaceRead(|_, _| {
            Some(WidgetPlace { area: 30, ..WidgetPlace::default() })
        }));
        harness.give(SORUSH, 1);
        harness.slot(SORUSH);
        let call = WidgetSorushInfo {
            pos: Some(to_vector(AVATAR_POS)),
            rot: Some(to_vector(AVATAR_ROT)),
            is_enter_vehicle: true,
            ..WidgetSorushInfo::default()
        };
        let req = quick(Some(quick_use_widget_req::Param::SorushInfo(call)));

        let plan = check(&harness, &req).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let expected = WidgetEffect::BoardVehicle {
            gadget: SORUSH_GADGET,
            pos: AVATAR_POS,
            rot: AVATAR_ROT,
        };
        assert_eq!(effect, expected);
        assert_eq!(
            check(&harness, &req).unwrap_err(),
            Retcode::ITEM_IN_COOLDOWN
        );
        assert_eq!(
            check(&harness, &quick(None)).unwrap_err(),
            Retcode::ITEM_IN_COOLDOWN
        );
    }

    #[test]
    fn a_quick_use_without_a_slotted_widget_is_refused() {
        let harness = Harness::new();
        let checked = check(&harness, &quick(None));
        assert_eq!(checked.err(), Some(Retcode::WIDGET_NOT_SET_QUICK_USE));
    }

    #[test]
    fn a_param_that_does_not_match_the_kind_is_refused() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 2);
        harness.slot(BUILDER);
        let feather = quick_use_widget_req::Param::ThunderBirdFeatherInfo(
            WidgetThunderBirdFeatherInfo::default(),
        );
        let camera = quick_use_widget_req::Param::CameraInfo(WidgetCameraInfo::default());

        let none = check(&harness, &quick(None));
        let wrong = check(&harness, &quick(Some(feather)));
        let also_wrong = check(&harness, &quick(Some(camera)));

        let refused = Some(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR);
        assert_eq!(
            (none.err(), wrong.err(), also_wrong.err()),
            (refused, refused, refused)
        );
    }

    #[test]
    fn stock_is_checked_before_the_group_cooldown() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 1);
        harness.slot(BUILDER);

        let req = quick(Some(location(Vec3::default())));
        let plan = check(&harness, &req).unwrap();
        apply_use(&mut harness.world, harness.player, plan);

        let again = check(&harness, &req);

        assert_eq!(again.err(), Some(Retcode::ITEM_COUNT_IS_ZERO));
    }

    #[test]
    fn apply_use_returns_the_spawn_effect_for_a_gadget_builder() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 2);
        harness.slot(BUILDER);
        let pos = Vec3::new(1.0, 2.0, 3.0);

        let plan = check(&harness, &quick(Some(location(pos)))).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let spawn = WidgetEffect::SpawnGadget {
            gadget: BUILDER_GADGET,
            pos,
            rot: Vec3::default(),
            lasting: Some(Duration::from_secs(6)),
            max_in_scene: 5,
            max_by_player: 1,
            anchor: None,
        };

        assert_eq!(effect, spawn);
        assert_eq!(harness.count(BUILDER), 1);

        let cooldowns = harness.sent_of::<WidgetCoolDownNotify>();
        let group = &cooldowns[0].group_cool_down_data_list[0];
        assert_eq!(
            (group.id, group.cool_down_time),
            (BUILDER_GROUP, NOW.0 + 120_000)
        );

        let again = check(&harness, &quick(Some(location(pos))));
        assert_eq!(again.err(), Some(Retcode::ITEM_IN_COOLDOWN));
    }

    #[test]
    fn force_ignore_cd_needs_the_testing_node() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 3);
        harness.slot(BUILDER);

        let mut req = quick(Some(location(Vec3::default())));
        let plan = check(&harness, &req).unwrap();
        apply_use(&mut harness.world, harness.player, plan);
        req.is_force_ignore_cd = true;

        let tester = PermissionSet::parse("testing.widget.ignore_cd").unwrap();
        let cx = context(&tester);

        let plain = check(&harness, &req);
        let testing = check_quick_use(&harness.world, harness.player, &req, &cx);

        assert_eq!(plain.err(), Some(Retcode::ITEM_IN_COOLDOWN));
        assert!(testing.is_ok());
    }

    #[test]
    fn an_activity_widget_answers_not_active() {
        let mut harness = Harness::new();
        harness.give(RING, 1);
        harness.slot(RING);

        let checked = check(&harness, &quick(None));

        assert_eq!(checked.err(), Some(Retcode::WIDGET_NOT_ACTIVE));
    }

    #[test]
    fn an_ability_group_generator_has_no_quick_use() {
        let mut harness = Harness::new();
        harness.give(BOTH_SLOTS, 1);
        harness.slot(BOTH_SLOTS);

        let checked = check(&harness, &quick(None));

        assert_eq!(checked.err(), Some(Retcode::FAIL));
    }

    #[test]
    fn a_feather_or_trigger_quick_use_starts_its_group_and_asks_for_nothing() {
        let mut harness = Harness::new();
        let mut used = Vec::new();
        for material in [FEATHER, TRIGGER] {
            harness.give(material, 1);
            harness.slot(material);

            let plan = check(&harness, &quick(None)).unwrap();
            let effect = apply_use(&mut harness.world, harness.player, plan);
            let started = harness.sent_of::<WidgetCoolDownNotify>();
            used.push((effect, started[0].group_cool_down_data_list[0].id));
        }

        let none = WidgetEffect::None;
        assert_eq!(used, [(none.clone(), FEATHER_GROUP), (none, TRIGGER_GROUP)]);
    }

    #[test]
    fn a_widget_with_no_known_kind_is_an_invalid_material() {
        let mut harness = Harness::new();
        harness.give(UNRESOLVED, 1);
        harness.slot(UNRESOLVED);

        let checked = check(&harness, &quick(None));

        assert_eq!(checked.err(), Some(Retcode::INVALID_WIDGET_MATERIAL_ID));
    }

    #[test]
    fn a_detector_asks_for_the_gather_point_and_a_miss_uses_the_fail_cooldown() {
        let mut harness = Harness::new();
        harness.give(DETECTOR, 2);
        harness.slot(DETECTOR);

        let plan = check(&harness, &quick(None)).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);
        on_detect_failed(&mut harness.world, harness.player, DETECTOR);

        let material = DETECTOR;
        assert_eq!(effect, WidgetEffect::FindGatherPoint { material });

        let cooldowns = harness.sent_of::<WidgetCoolDownNotify>();
        let last = &cooldowns.last().unwrap().group_cool_down_data_list[0];
        assert!(!last.is_success);
        assert_eq!(last.cool_down_time, NOW.0 + 5_000);
    }

    #[test]
    fn a_bag_use_places_the_anchor_point_at_the_avatar_whatever_the_request_says() {
        let mut harness = Harness::new();
        harness.give(WAYPOINT, 1);
        let far_off = Vec3::new(5000.0, 6.0, -7000.0);

        let plan = check_bag(&harness, &bag(WAYPOINT, Some(far_off))).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let WidgetEffect::SpawnGadget { pos, rot, anchor, .. } = effect else {
            panic!("{effect:?}");
        };

        assert_eq!((pos, rot), (AVATAR_POS, AVATAR_ROT));

        let anchors = harness.state().anchors;
        assert_eq!(anchors.len(), 1);
        assert_eq!(anchor, Some(anchors[0].id));
        assert_eq!(
            (anchors[0].scene, anchors[0].pos, anchors[0].rot),
            (SceneId(3), AVATAR_POS, AVATAR_ROT)
        );
        assert_eq!(harness.count(WAYPOINT), 0);
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn an_anchor_point_outside_the_players_own_world_is_refused() {
        let mut harness = Harness::new();
        harness.give(WAYPOINT, 1);
        let permissions = PermissionSet::empty();
        let visiting = UseContext { in_own_world: false, ..context(&permissions) };

        let req = bag(WAYPOINT, None);
        let checked = check_bag_use(&harness.world, harness.player, &req, &visiting);

        assert_eq!(checked.err(), Some(Retcode::NOT_IN_SELF_SCENE));
    }

    #[test]
    fn an_anchor_point_needs_no_location_and_skips_the_group_cooldown() {
        let mut harness = Harness::new();
        harness.give(WAYPOINT, 1);
        let (world, player) = (&mut harness.world, harness.player);
        cooldown::start_and_notify(world, player, CdGroupId(10), UseOutcome::Success);

        let checked = check_bag(&harness, &bag(WAYPOINT, None));

        assert!(checked.is_ok(), "{checked:?}");
    }

    #[test]
    fn an_expired_anchor_point_makes_room_for_the_next() {
        let mut harness = Harness::new();
        harness.give(WAYPOINT, 2);

        let plan = check_bag(&harness, &bag(WAYPOINT, None)).unwrap();
        apply_use(&mut harness.world, harness.player, plan);
        harness.sent();

        let first_end = harness.state().anchors[0].end;
        harness.set_now(UnixMillis(first_end.0 + 1));

        let plan = check_bag(&harness, &bag(WAYPOINT, None)).unwrap();
        apply_use(&mut harness.world, harness.player, plan);

        let anchors = harness.state().anchors;
        assert_eq!(anchors.len(), 1);
        assert!(anchors[0].end > first_end);
        let notify = harness.sent_of::<AnchorPointDataNotify>();
        assert_eq!(notify.last().unwrap().anchor_point_list.len(), 1);
    }

    #[test]
    fn only_an_anchor_point_bonfire_buff_or_creator_widget_is_used_from_the_bag() {
        let mut harness = Harness::new();
        let unowned = check_bag(&harness, &bag(BUILDER, Some(Vec3::default())));
        harness.give(BUILDER, 1);
        harness.give(BUFF_TOY, 1);

        let builder = check_bag(&harness, &bag(BUILDER, Some(Vec3::default())));
        let buff = check_bag(&harness, &bag(BUFF_TOY, None));

        assert_eq!(unowned.err(), Some(Retcode::ITEM_COUNT_IS_ZERO));
        assert_eq!(builder.err(), Some(Retcode::FAIL));
        let effect = apply_use(&mut harness.world, harness.player, buff.unwrap());
        assert_eq!(effect, WidgetEffect::AddTeamBuff { buff: BUFF });
    }

    #[test]
    fn a_buff_toy_gives_an_avatar_buff_to_the_avatar_and_a_team_buff_to_the_team() {
        let avatar = buff_effect(BUFF, ServerBuffType::Avatar);
        let team = buff_effect(BUFF, ServerBuffType::Team);
        let none = buff_effect(BUFF, ServerBuffType::None);
        let other = buff_effect(BUFF, ServerBuffType::Other);

        assert_eq!(avatar, Ok(WidgetEffect::AddAvatarBuff { buff: BUFF }));
        assert_eq!(team, Ok(WidgetEffect::AddTeamBuff { buff: BUFF }));
        assert_eq!((none, other), (Err(Retcode::FAIL), Err(Retcode::FAIL)));
    }

    #[test]
    fn a_buff_toy_whose_buff_has_no_row_is_refused_before_its_group_starts() {
        let mut harness = Harness::new();
        harness.give(UNKNOWN_BUFF_TOY, 1);

        let refused = check_bag(&harness, &bag(UNKNOWN_BUFF_TOY, None));

        assert_eq!(refused.err(), Some(Retcode::FAIL));
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn a_bag_use_of_a_material_with_no_widget_row_fails_before_the_use_checks() {
        let mut harness = Harness::new();

        let unowned = check_bag(&harness, &bag(PLAIN, None));
        harness.give(PLAIN, 1);
        let owned = check_bag(&harness, &bag(PLAIN, None));

        assert_eq!(
            (unowned.err(), owned.err()),
            (Some(Retcode::FAIL), Some(Retcode::FAIL))
        );
    }

    #[test]
    fn a_gadget_creator_creates_where_the_request_says_behind_its_group_cooldown() {
        let mut harness = Harness::new();
        harness.give(ABODE, 1);
        let pos = Vec3::new(1.0, 2.0, 3.0);
        let req = bag_creator(WidgetCreatorOpType::NONE, 0, pos);

        let plan = check_bag(&harness, &req).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let create = WidgetEffect::CreateGadget {
            gadget: ABODE_GADGET,
            pos,
            rot: AVATAR_ROT,
            retract: Retract::Nothing,
        };

        assert_eq!(effect, create);
        assert_eq!(harness.count(ABODE), 1);

        let cooldowns = harness.sent_of::<WidgetCoolDownNotify>();
        let group = &cooldowns[0].group_cool_down_data_list[0];
        assert_eq!(
            (group.id, group.cool_down_time),
            (ABODE_GROUP, NOW.0 + 5_000)
        );

        let again = check_bag(&harness, &req);
        assert_eq!(again.err(), Some(Retcode::ITEM_IN_COOLDOWN));
    }

    #[test]
    fn the_crystalfly_trap_is_placed_from_the_bag_and_only_ever_created() {
        let mut harness = Harness::new();
        harness.give(TRAP, 1);
        let place = bag_creator(WidgetCreatorOpType::NONE, 0, AVATAR_POS);
        let retract = bag_creator(WidgetCreatorOpType::RETRACT, 9, AVATAR_POS);
        let of_trap = |req| WidgetDoBagReq { material_id: TRAP.0, ..req };

        let plan = check_bag(&harness, &of_trap(place)).unwrap();
        let retracted = check_bag(&harness, &of_trap(retract));

        assert_eq!(
            plan.effect,
            WidgetEffect::PlaceWispCage {
                gadget: TRAP_GADGET,
                pos: AVATAR_POS,
                rot: AVATAR_ROT,
            }
        );
        assert_eq!(plan.group, CdGroupId(TRAP_GROUP));
        assert_eq!(retracted.err(), Some(Retcode::FAIL));
    }

    #[test]
    fn retract_and_create_asks_to_retract_the_oldest_first() {
        let mut harness = Harness::new();
        harness.give(ABODE, 1);
        let req = bag_creator(WidgetCreatorOpType::RETRACT_AND_CREATE, 0, AVATAR_POS);

        let plan = check_bag(&harness, &req).unwrap();

        let create = WidgetEffect::CreateGadget {
            gadget: ABODE_GADGET,
            pos: AVATAR_POS,
            rot: AVATAR_ROT,
            retract: Retract::Oldest,
        };

        assert_eq!(plan.effect, create);
    }

    #[test]
    fn a_creator_retract_needs_an_entity_and_skips_the_group_cooldown() {
        let mut harness = Harness::new();
        harness.give(ABODE, 1);
        let (world, player) = (&mut harness.world, harness.player);
        cooldown::start_and_notify(world, player, CdGroupId(ABODE_GROUP), UseOutcome::Success);
        harness.sent();

        let none = check_bag(
            &harness,
            &bag_creator(WidgetCreatorOpType::RETRACT, 0, AVATAR_POS),
        );
        let req = bag_creator(WidgetCreatorOpType::RETRACT, 77, AVATAR_POS);
        let plan = check_bag(&harness, &req).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        assert_eq!(none.err(), Some(Retcode::FAIL));
        assert_eq!(effect, WidgetEffect::RetractGadget { entity_id: 77 });
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
    }

    #[test]
    fn a_gadget_creator_without_its_creator_param_fails() {
        let mut harness = Harness::new();
        harness.give(ABODE, 1);
        harness.slot(ABODE);
        let info = creator(WidgetCreatorOpType::NONE, 0, AVATAR_POS);
        let creator = quick_use_widget_req::Param::CreatorInfo(info);

        let located = check_bag(&harness, &bag(ABODE, Some(AVATAR_POS)));
        let bare = check(&harness, &quick(None));
        let quick_use = check(&harness, &quick(Some(creator)));

        assert_eq!(located.err(), Some(Retcode::FAIL));
        assert_eq!(bare.err(), Some(Retcode::FAIL));
        let WidgetEffect::CreateGadget { gadget, .. } = quick_use.unwrap().effect else {
            panic!("not a create");
        };

        assert_eq!(gadget, ABODE_GADGET);
    }

    #[test]
    fn a_client_detector_use_leaves_its_group_to_the_script() {
        let mut harness = Harness::new();
        harness.give(CLIENT_DETECTOR, 1);
        harness.slot(CLIENT_DETECTOR);

        let plan = check(&harness, &quick(None)).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let detect = WidgetEffect::DetectNearby {
            material: CLIENT_DETECTOR,
            gadget: None,
            found: None,
        };

        assert_eq!(effect, detect);
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
        assert!(check(&harness, &quick(None)).is_ok());
    }

    fn detection(config_id_list: Vec<u32>) -> QuickUseWidgetReq {
        let info = WidgetClientDetectorInfo {
            config_id_list,
            ..WidgetClientDetectorInfo::default()
        };
        quick(Some(quick_use_widget_req::Param::ClientDetectorInfo(info)))
    }

    fn detected(
        harness: &mut Harness,
        req: &QuickUseWidgetReq,
    ) -> (WidgetEffect, WidgetCoolDownData) {
        harness.give(CLIENT_DETECTOR, 1);
        harness.slot(CLIENT_DETECTOR);

        let plan = check(harness, req).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        let [notify] = harness
            .sent_of::<WidgetCoolDownNotify>()
            .try_into()
            .unwrap();
        let [data] = notify.group_cool_down_data_list.try_into().unwrap();

        (effect, data)
    }

    #[test]
    fn a_7_2_client_detection_that_found_configs_starts_the_success_cooldown() {
        let mut harness = Harness::new();

        let (effect, data) = detected(&mut harness, &detection(vec![1001, 1002]));

        let detect = WidgetEffect::DetectNearby {
            material: CLIENT_DETECTOR,
            gadget: None,
            found: Some(true),
        };

        assert_eq!(effect, detect);

        let ends = NOW.0 + 30_000;
        assert_eq!(
            (data.id, data.cool_down_time),
            (CLIENT_DETECTOR_GROUP, ends)
        );
        assert!(data.is_success);

        let again = check(&harness, &detection(vec![1001]));
        assert_eq!(again.err(), Some(Retcode::ITEM_IN_COOLDOWN));
    }

    #[test]
    fn a_7_2_client_detection_that_found_nothing_starts_the_fail_cooldown() {
        let mut harness = Harness::new();

        let (effect, data) = detected(&mut harness, &detection(Vec::new()));

        let detect = WidgetEffect::DetectNearby {
            material: CLIENT_DETECTOR,
            gadget: None,
            found: Some(false),
        };

        assert_eq!(effect, detect);
        let ends = NOW.0 + 5_000;
        assert_eq!(
            (data.id, data.cool_down_time),
            (CLIENT_DETECTOR_GROUP, ends)
        );
        assert!(!data.is_success);
    }

    #[test]
    fn a_scan_camera_has_no_quick_use() {
        let mut harness = Harness::new();
        harness.give(SCAN_CAMERA, 1);
        harness.slot(SCAN_CAMERA);
        let camera = quick_use_widget_req::Param::CameraInfo(WidgetCameraInfo::default());

        let checked = check(&harness, &quick(Some(camera)));

        assert_eq!(checked.err(), Some(Retcode::FAIL));
    }

    #[test]
    fn a_collector_quick_use_spends_a_point_and_none_left_is_refused() {
        let mut harness = Harness::new();
        harness.give(COLLECTOR, 1);
        harness.slot(COLLECTOR);

        let empty = check(&harness, &quick(None)).err();
        let mut entity = harness.world.entity_mut(harness.player);
        let mut state = entity.entry::<WidgetState>().or_default().into_mut();
        state.collectors.insert(COLLECTOR, 2);

        let plan = check(&harness, &quick(None)).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);
        let data = report::collector_data(&harness.world, harness.player, COLLECTOR).unwrap();

        assert_eq!(empty, Some(Retcode::WIDGET_CLIENT_COLLECTOR_NEED_POINTS));
        assert_eq!(effect, WidgetEffect::None);
        assert_eq!((data.curr_points, data.max_points), (1, 5));

        let started = harness.sent_of::<WidgetCoolDownNotify>();
        assert_eq!(started[0].group_cool_down_data_list[0].id, 9);
        assert_eq!(harness.count(COLLECTOR), 1);
    }
}
