//! Using a widget: the player-side checks, `WidgetUsePlan` and the `WidgetEffect` the seam runs.

use std::time::Duration;

use open_shen_ecs::prelude::*;
use open_shen_player_core::item::{self, Cost, CostToken};
use open_shen_proto::game::{
    ActionReasonType, QuickUseWidgetReq, WidgetCreateLocationInfo, WidgetDoBagReq,
    quick_use_widget_req, widget_do_bag_req,
};
use open_shen_types::{GadgetId, ItemCount, ItemId, PermissionSet, Retcode, SceneId, Vec3};

use crate::anchor;
use crate::config::{CdGroupId, ConsumeMode, WidgetConfig};
use crate::cooldown::{self, Cooldowns, UseOutcome};
use crate::kind::WidgetKind;
use crate::slot::{WidgetSlots, check_usable};
use crate::state::WidgetState;

/// What a successful use asks the world for; the seam runs it after `apply_use`.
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
    },
    DetectTreasureSpots {
        material: ItemId,
    },
    ScanEntity {
        entity_id: u32,
    },
    /// To the current avatar; the seam picks it.
    AttachAbility {
        group: String,
    },
    DetachAbility {
        group: String,
    },
    AddAvatarBuff {
        buff: u32,
    },
    Transfer {
        scene: SceneId,
        pos: Vec3,
        rot: Vec3,
    },
}

/// The request's oneof, the same for a quick use and a bag use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UseParam {
    None,
    Location { pos: Vec3, rot: Vec3 },
    Camera { entity_id: u32 },
    Other,
}

impl UseParam {
    pub fn of_quick_use(req: &QuickUseWidgetReq) -> Self {
        use quick_use_widget_req::Param;
        match &req.param {
            None => Self::None,
            Some(Param::LocationInfo(location)) => location_of(location),
            Some(Param::CameraInfo(camera)) => Self::Camera {
                entity_id: camera.target_entity_id,
            },
            Some(_) => Self::Other,
        }
    }

    pub fn of_bag(req: &WidgetDoBagReq) -> Self {
        use widget_do_bag_req::OpInfo;
        match &req.op_info {
            None => Self::None,
            Some(OpInfo::LocationInfo(location)) => location_of(location),
            Some(_) => Self::Other,
        }
    }
}

fn location_of(location: &WidgetCreateLocationInfo) -> UseParam {
    let read = |vector: &Option<_>| vector.as_ref().map(from_vector).unwrap_or_default();
    UseParam::Location {
        pos: read(&location.pos),
        rot: read(&location.rot),
    }
}

/// What the seam knows and this crate does not: the scene and the caller's permissions.
#[derive(Clone, Copy, Debug)]
pub struct UseContext<'a> {
    pub scene: SceneId,
    pub permissions: &'a PermissionSet,
}

#[derive(Debug)]
pub struct WidgetUsePlan {
    pub material: ItemId,
    pub kind: WidgetKind,
    pub group: CdGroupId,
    pub effect: WidgetEffect,
    cost: Option<CostToken>,
    anchor: Option<AnchorPlacement>,
}

#[derive(Clone, Copy, Debug)]
struct AnchorPlacement {
    scene: SceneId,
    pos: Vec3,
    rot: Vec3,
}

/// Official `quickUseWidgetNew`: slot, use checks, kind, cooldown, param, then the item.
pub fn check_quick_use(
    world: &World,
    player: Entity,
    req: &QuickUseWidgetReq,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let slots = world.get::<WidgetSlots>(player);
    let material = slots
        .and_then(|slots| slots.quick_use)
        .ok_or(Retcode::WIDGET_NOT_SET_QUICK_USE)?;
    let ignore_cd = cooldown::may_ignore(req.is_force_ignore_cd, cx.permissions);
    check_use(
        world,
        player,
        material,
        UseParam::of_quick_use(req),
        ignore_cd,
        cx,
    )
}

/// Official `WidgetDoBagReq`: only a widget no slot takes is used from the bag.
pub fn check_bag_use(
    world: &World,
    player: Entity,
    req: &WidgetDoBagReq,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let material = ItemId(req.material_id);
    let config = WidgetConfig::find(&data, material).ok_or(Retcode::FAIL)?;
    if !config.slots.is_empty() {
        return Err(Retcode::FAIL);
    }
    check_use(world, player, material, UseParam::of_bag(req), false, cx)
}

fn check_use(
    world: &World,
    player: Entity,
    material: ItemId,
    param: UseParam,
    ignore_cd: bool,
    cx: &UseContext,
) -> Result<WidgetUsePlan, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let config = check_usable(world, player, &data, material)?;
    let kind = config.kind.ok_or(Retcode::INVALID_WIDGET_MATERIAL_ID)?;

    let now = world.resource::<WallClock>().now();
    if !ignore_cd {
        let cd = world.get::<Cooldowns>(player).cloned().unwrap_or_default();
        cooldown::check(&cd, data.widget(), config.group, now)?;
    }

    let effect = effect_of(kind, &config, param)?;
    let anchor = match (kind, param) {
        (WidgetKind::AnchorPoint, UseParam::Location { pos, rot }) => {
            let state = world
                .get::<WidgetState>(player)
                .cloned()
                .unwrap_or_default();
            anchor::check_place(&state, &config, cx.scene, now)?;
            Some(AnchorPlacement {
                scene: cx.scene,
                pos,
                rot,
            })
        }
        _ => None,
    };
    let cost = match config.consume {
        ConsumeMode::Keep => None,
        ConsumeMode::ConsumeOne => Some(check_one(world, player, material, kind)?),
    };

    Ok(WidgetUsePlan {
        material,
        kind,
        group: config.group,
        effect,
        cost,
        anchor,
    })
}

/// The effect a kind's use asks for; a param of the wrong shape is `QUICK_USE_REQ_PARAM_ERROR`.
pub fn effect_of(
    kind: WidgetKind,
    config: &WidgetConfig,
    param: UseParam,
) -> Result<WidgetEffect, Retcode> {
    let material = config.material;
    let effect = match (kind, param) {
        (WidgetKind::Activity, _) => return Err(Retcode::WIDGET_NOT_ACTIVE),
        (
            WidgetKind::GadgetBuilder | WidgetKind::Bonfire | WidgetKind::AnchorPoint,
            UseParam::Location { pos, rot },
        ) => WidgetEffect::SpawnGadget {
            gadget: config.gadget.ok_or(Retcode::NOT_FOUND_CONFIG)?,
            pos,
            rot,
            lasting: config.lasting,
            max_in_scene: config.max_in_scene,
            max_by_player: config.max_by_player,
        },
        (WidgetKind::GadgetBuilder | WidgetKind::Bonfire | WidgetKind::AnchorPoint, _) => {
            return Err(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR);
        }
        (WidgetKind::Camera | WidgetKind::ScanCamera, UseParam::Camera { entity_id }) => {
            WidgetEffect::ScanEntity { entity_id }
        }
        (WidgetKind::Camera | WidgetKind::ScanCamera, _) => {
            return Err(Retcode::WIDGET_QUICK_USE_REQ_PARAM_ERROR);
        }
        (
            WidgetKind::OpenPage
            | WidgetKind::ToyInstrument
            | WidgetKind::ToyCrystal
            | WidgetKind::QuickHitTree
            | WidgetKind::TakePhoto
            | WidgetKind::LunchBox,
            _,
        ) => WidgetEffect::None,
        (WidgetKind::AddBuffToy, _) => WidgetEffect::AddAvatarBuff {
            buff: config.buff.ok_or(Retcode::FAIL)?,
        },
        (WidgetKind::ClientDetector, _) => WidgetEffect::DetectNearby {
            material,
            gadget: config.gadget,
        },
        (WidgetKind::OneoffGatherPointDetector, _) => WidgetEffect::FindGatherPoint { material },
        (WidgetKind::LightStone, _) => WidgetEffect::FindSkyCrystal { material },
        (WidgetKind::TreasureMapDetector, _) => WidgetEffect::DetectTreasureSpots { material },
        (
            WidgetKind::GadgetCreator
            | WidgetKind::AbilityGroupGenerator
            | WidgetKind::ClientCollector
            | WidgetKind::CaptureAnimal
            | WidgetKind::AttachAbilityGroup
            | WidgetKind::UseAttachAbilityTrigger
            | WidgetKind::ThunderBirdFeather
            | WidgetKind::WeatherWizard
            | WidgetKind::Background
            | WidgetKind::FireworksLauncher,
            _,
        ) => return Err(Retcode::FAIL),
    };

    Ok(effect)
}

fn check_one(
    world: &World,
    player: Entity,
    material: ItemId,
    kind: WidgetKind,
) -> Result<CostToken, Retcode> {
    let cost = Cost(vec![ItemCount {
        item: material,
        count: 1,
    }]);
    item::check_cost(world, player, &cost, reason_of(kind)).map_err(|retcode| Retcode(retcode.0))
}

/// The generated `USE_WIDGET_*` reasons; other kinds use `PLAYER_USE_ITEM`.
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

/// Pays, starts the group's cooldown as a success, keeps the kind's state, returns the effect.
pub fn apply_use(world: &mut World, player: Entity, plan: WidgetUsePlan) -> WidgetEffect {
    let WidgetUsePlan {
        group,
        effect,
        cost,
        anchor,
        kind,
        ..
    } = plan;
    if let Some(cost) = cost {
        item::pay(world, cost);
    }
    cooldown::start_and_notify(world, player, group, UseOutcome::Success);

    let now = world.resource::<WallClock>().now();
    let data = world.resource::<GameData>().0.clone();
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<WidgetState>().or_default().into_mut();
    if kind == WidgetKind::Bonfire {
        state.last_bonfire_use = Some(now);
    }
    let placed = anchor.zip(anchor::anchor_config(&data));
    if let Some((at, config)) = placed {
        anchor::place(&mut state, &config, at.scene, at.pos, at.rot, now);
        anchor::notify(world, player);
    }

    effect
}

/// A detection that found nothing restarts the group as a failure, official `coolDownFail`.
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
        Vector, WidgetCameraInfo, WidgetCoolDownNotify, WidgetThunderBirdFeatherInfo,
    };
    use open_shen_types::UnixMillis;

    use super::*;
    use crate::testing::*;

    fn location(pos: Vec3) -> quick_use_widget_req::Param {
        quick_use_widget_req::Param::LocationInfo(WidgetCreateLocationInfo {
            pos: Some(to_vector(pos)),
            rot: Some(Vector::default()),
            ..WidgetCreateLocationInfo::default()
        })
    }

    fn quick(param: Option<quick_use_widget_req::Param>) -> QuickUseWidgetReq {
        QuickUseWidgetReq {
            param,
            ..QuickUseWidgetReq::default()
        }
    }

    fn check(harness: &Harness, req: &QuickUseWidgetReq) -> Result<WidgetUsePlan, Retcode> {
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            permissions: &permissions,
        };
        check_quick_use(&harness.world, harness.player, req, &cx)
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
    fn a_consuming_widget_without_stock_is_refused_before_cooldown_starts() {
        let mut harness = Harness::new();
        harness.give(BUILDER, 1);
        harness.slot(BUILDER);
        let req = quick(Some(location(Vec3::default())));
        let plan = check(&harness, &req).unwrap();
        apply_use(&mut harness.world, harness.player, plan);
        harness.sent();
        harness.set_now(UnixMillis(NOW.0 + 1_000_000));

        let again = check(&harness, &req);

        assert_eq!(again.err(), Some(Retcode::ITEM_COUNT_IS_ZERO));
        assert!(harness.sent_of::<WidgetCoolDownNotify>().is_empty());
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
        let cx = UseContext {
            scene: SceneId(3),
            permissions: &tester,
        };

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
    fn a_bag_use_places_an_anchor_point() {
        let mut harness = Harness::new();
        harness.give(WAYPOINT, 1);
        let req = WidgetDoBagReq {
            material_id: WAYPOINT.0,
            op_info: Some(widget_do_bag_req::OpInfo::LocationInfo(
                WidgetCreateLocationInfo {
                    pos: Some(to_vector(Vec3::new(5.0, 6.0, 7.0))),
                    ..WidgetCreateLocationInfo::default()
                },
            )),
            ..WidgetDoBagReq::default()
        };
        let permissions = PermissionSet::empty();
        let cx = UseContext {
            scene: SceneId(3),
            permissions: &permissions,
        };

        let plan = check_bag_use(&harness.world, harness.player, &req, &cx).unwrap();
        let effect = apply_use(&mut harness.world, harness.player, plan);

        assert!(matches!(effect, WidgetEffect::SpawnGadget { .. }));
        let anchors = harness.state().anchors;
        assert_eq!(anchors.len(), 1);
        assert_eq!(
            (anchors[0].scene, anchors[0].pos),
            (SceneId(3), Vec3::new(5.0, 6.0, 7.0))
        );
        assert_eq!(harness.count(WAYPOINT), 0);
        let slotted = WidgetDoBagReq {
            material_id: BUILDER.0,
            ..req
        };
        let refused = check_bag_use(&harness.world, harness.player, &slotted, &cx);
        assert_eq!(refused.err(), Some(Retcode::FAIL));
    }
}
