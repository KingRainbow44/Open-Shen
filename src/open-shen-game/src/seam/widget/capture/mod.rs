//! `WidgetCaptureAnimalReq`: the widget's capture net.

pub(super) mod avatar;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::config::{ConsumeMode, WidgetConfig};
use open_shen_feature_widget::slot::WidgetSlots;
use open_shen_feature_widget::widgets::capture::{self, CaptureDrop, CaptureLoot, CaptureTrifle};
use open_shen_lua::ScriptEvent;
use open_shen_player_core::item::{self, ActionReason, Cost, CostToken};
use open_shen_player_quest::QuestTrigger;
use open_shen_player_watcher::{WatcherEvent, feed};
use open_shen_proto::game::{
    ActionReasonType, VisionType, WidgetCaptureAnimalReq, WidgetCaptureAnimalRsp,
};
use open_shen_resources::MaterialType;
use open_shen_types::{
    ClientSeq, EntityId, ItemCount, ItemId, ItemLimitType, MonsterId, Retcode, Uid, Vec3,
};
use open_shen_world_gadget::interact::{INTERACT_REJECT_FALLBACK_M, InteractDistance};
use open_shen_world_gadget::loot::trifle::{self, DropOrigin, TRIFLE_LIFETIME};
use open_shen_world_gadget::monster::Monster;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::ids::entity_by_id;
use tracing::warn;

use super::{avatar_pos, retcode};

/// A refusal once the skill is checked.
///
/// Only `KeepSkill` leaves it armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    KeepSkill(Retcode),
    SpendSkill(Retcode),
}

/// What the scene says about the target, read before any decision.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sighting {
    target: Option<Vec3>,
    monster: Option<MonsterId>,
    avatar: Option<Vec3>,
    reach: f32,
}

/// A monster found in the scene, still standing.
#[derive(Clone, Copy, Debug)]
struct Prey {
    entity: Entity,
    id: EntityId,
    monster: MonsterId,
}

pub(super) fn on_capture_animal(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WidgetCaptureAnimalReq,
) -> WidgetCaptureAnimalRsp {
    let mut rsp = WidgetCaptureAnimalRsp::default();
    let result = capture_animal(world, ctx, &req, &mut rsp);
    rsp.retcode = retcode(result);

    rsp
}

/// The console's `widget net`: the request handled as if the player's client had sent it.
pub(crate) fn capture_by_console(
    world: &mut World,
    player: Entity,
    req: WidgetCaptureAnimalReq,
) -> i32 {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return Retcode::FAIL.0;
    };
    let ctx = HandlerCtx {
        uid,
        player,
        client_seq: ClientSeq::default(),
        sent_ms: None,
    };

    on_capture_animal(world, &ctx, req).retcode
}

/// Every refusal past the skill check disarms it, but the two that keep it armed.
fn capture_animal(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &WidgetCaptureAnimalReq,
    rsp: &mut WidgetCaptureAnimalRsp,
) -> Result<(), Retcode> {
    let material = ItemId(req.material_id);
    let slotted = world
        .get::<WidgetSlots>(ctx.player)
        .and_then(|slots| slots.quick_use);
    if slotted == Some(material) {
        rsp.material_id = material.0;
    }

    let config = capture::check_capture(world, ctx.player, material)?;

    let scene = world.get::<ScenePresence>(ctx.player).map(|at| at.scene);
    let scene = scene.ok_or(Retcode::AVATAR_NOT_ON_SCENE)?;
    rsp.pos = req.pos.clone();
    if !capture::is_armed(world, ctx.player, material) {
        return Err(Retcode::ITEM_IN_COOLDOWN);
    }

    let id = EntityId::from_raw(req.entity_id);
    let target = (req.entity_id != 0)
        .then(|| entity_by_id(world, scene, id))
        .flatten();

    let caught = match check_target(sight(world, ctx.player, target)) {
        Ok(monster) => {
            let prey = Prey {
                entity: target.expect("a sighted monster has an entity"),
                id,
                monster,
            };
            catch(world, ctx, &config, prey, rsp)
        }
        Err(Refusal::KeepSkill(retcode)) => return Err(retcode),
        Err(Refusal::SpendSkill(retcode)) => Err(retcode),
    };

    capture::disarm(world, ctx.player, material);

    caught
}

fn sight(world: &World, player: Entity, target: Option<Entity>) -> Sighting {
    let reach = world
        .get_resource::<InteractDistance>()
        .map_or(INTERACT_REJECT_FALLBACK_M, |distance| distance.reject_m);
    let at = |entity: Entity| world.get::<Transform>(entity).map(|at| at.pos);
    let monster = |entity: Entity| world.get::<Monster>(entity).map(|it| it.monster_id);

    Sighting {
        target: target.and_then(at),
        monster: target.and_then(monster),
        avatar: avatar_pos(world, player),
        reach,
    }
}

/// Checks in order: the entity, the avatar, its reach (a `NaN` is too far), then a monster.
fn check_target(sighting: Sighting) -> Result<MonsterId, Refusal> {
    let target = sighting.target.ok_or(Refusal::SpendSkill(
        Retcode::WIDGET_CAPTURE_ANIMAL_NOT_EXIST,
    ))?;
    let avatar = sighting.avatar.ok_or(Refusal::KeepSkill(Retcode::FAIL))?;
    let within = avatar.distance(target) <= sighting.reach;
    if !within {
        return Err(Refusal::KeepSkill(Retcode::DISTANCE_LONG));
    }

    sighting.monster.ok_or(Refusal::SpendSkill(
        Retcode::WIDGET_CAPTURE_ANIMAL_CAN_NOT_CAPTURE,
    ))
}

/// Captures past the target: tags, stock, loot and the bag, then the capture itself.
fn catch(
    world: &mut World,
    ctx: &HandlerCtx,
    config: &WidgetConfig,
    prey: Prey,
    rsp: &mut WidgetCaptureAnimalRsp,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let material = config.material;
    if !capture::can_capture(&data, material, prey.monster) {
        return Err(Retcode::WIDGET_CAPTURE_ANIMAL_CAN_NOT_CAPTURE);
    }

    let cost = check_stock(world, ctx.player, config)?;
    let loot = capture::loot(&data, material, prey.monster)?;

    grant_loot(world, ctx, cost, &loot, prey.entity)?;
    report_capture(world, ctx, config, prey, rsp);

    Ok(())
}

fn grant_loot(
    world: &mut World,
    ctx: &HandlerCtx,
    cost: Option<CostToken>,
    loot: &CaptureLoot,
    monster: Entity,
) -> Result<(), Retcode> {
    // One reason covers the batch, so it lands under the last drop's limit type.
    let last = loot.drops.last().map(|drop| drop.item_limit);
    let reason = ActionReason::limited(
        ActionReasonType::CAPTURE_ANIMAL_SUCC,
        last.unwrap_or(ItemLimitType::CAPTURE_REWARD),
    );
    let items = roll(world, ctx.player, &loot.drops);
    item::check_loose(world, ctx.player, &items, reason)
        .map_err(|_| Retcode::WIDGET_CAPTURE_ANIMAL_DROP_BAG_LIMIT)?;

    if let Some(cost) = cost {
        item::pay(world, cost);
    }
    item::grant(world, ctx.player, &items, reason);
    lay_trifles(world, ctx.uid, monster, loot);

    Ok(())
}

/// Raises the quest trigger, watcher and group events, then removes the caught monster.
fn report_capture(
    world: &mut World,
    ctx: &HandlerCtx,
    config: &WidgetConfig,
    prey: Prey,
    rsp: &mut WidgetCaptureAnimalRsp,
) {
    let data = world.resource::<GameData>().0.clone();
    let material = config.material;

    let trigger = QuestTrigger::CaptureSucc { monster_id: prey.monster, material_id: material };
    super::super::quest::raise(world, ctx.player, trigger);

    let captured = WatcherEvent::AnimalCaptured {
        material_id: material,
        monster_id: prey.monster,
        describe_id: data
            .monster()
            .monsters
            .get(prey.monster)
            .map(|row| row.describe_id),
        match_tags: capture::match_tags(&data, material, prey.monster),
    };
    feed(world, ctx.player, &captured);

    #[cfg(feature = "feature-achievement")]
    record_capture(world, ctx.player, prey.monster, config.enters_codex);

    let from = world.get::<FromGroup>(prey.entity).copied();
    let monster_type = world
        .get::<Monster>(prey.entity)
        .map_or(0, |it| it.kind.code());
    let event = ScriptEvent {
        param1: material.0.into(),
        param2: prey.monster.0.into(),
        param4: monster_type.into(),
        source_eid: Some(prey.id),
        ..ScriptEvent::default()
    };
    raise(world, from, EventType::AnyMonsterCapture, event.clone());
    rsp.entity_id = prey.id.raw();

    let vision = VisionContext {
        kind: VisionType::CAPTURE_DISAPPEAR,
        param: ctx.uid.0,
    };
    despawn_entities(world, &[prey.entity], vision);
    raise(world, from, EventType::AnyMonsterCaptureAndDisappear, event);
}

/// Checks one of the material is held, for a consumed row only.
fn check_stock(
    world: &World,
    player: Entity,
    config: &WidgetConfig,
) -> Result<Option<CostToken>, Retcode> {
    if config.consume == ConsumeMode::Keep {
        return Ok(None);
    }

    let line = ItemCount { item: config.material, count: 1 };
    let reason = ActionReasonType::USE_WIDGET_CAPTURE_ANIMAL;
    let token = item::check_cost(world, player, &Cost(vec![line]), reason);

    token.map(Some).map_err(|_| Retcode::ITEM_COUNT_NOT_ENOUGH)
}

/// Rolls each drop under its tag's limit type.
///
/// A broken drop yields nothing.
pub(super) fn roll(world: &mut World, player: Entity, drops: &[CaptureDrop]) -> Vec<ItemCount> {
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut items = Vec::new();
    for &CaptureDrop { drop, item_limit } in drops {
        match item::roll_drop(world, player, drop, 1, level, item_limit) {
            Ok(rolled) => items.extend(rolled),
            Err(error) => warn!("capture drop {drop} granted nothing: {error}"),
        }
    }

    items
}

/// Lays a trifle per tag's type.
///
/// An unknown or fake absorbate item ends it.
pub(super) fn lay_trifles(world: &mut World, uid: Uid, monster: Entity, loot: &CaptureLoot) {
    let data = world.resource::<GameData>().0.clone();
    let reason = ActionReasonType::CAPTURE_ANIMAL_SUCC;
    let Some(origin) = trifle::drop_origin(world, monster, uid, reason) else {
        return;
    };

    for (index, &CaptureTrifle { item, item_limit }) in loot.trifles.iter().enumerate() {
        let row = data.item().materials.get(item);
        if row.is_none_or(|row| row.material_type == MaterialType::FakeAbsorbate) {
            warn!("capture trifle {item} is no droppable material, the rest are skipped");
            break;
        }

        let at = DropOrigin {
            pos: trifle::scatter(world, origin.pos, index),
            item_limit,
            ..origin
        };
        let item = ItemCount { item, count: 1 };
        trifle::spawn_trifle(world, &at, item, false, Some(TRIFLE_LIFETIME));
    }
}

/// Every catch counts, only an entering one unlocks its entry.
#[cfg(feature = "feature-achievement")]
fn record_capture(world: &mut World, player: Entity, monster_id: MonsterId, enters_codex: bool) {
    use open_shen_feature_achievement::CodexInput;

    let record_catch = super::super::achievement::record_catch;
    record_catch(world, player, CodexInput::AnimalNetted { monster_id });
    if enters_codex {
        record_catch(world, player, CodexInput::AnimalCaptured { monster_id });
    }
}

pub(super) fn raise(
    world: &mut World,
    from: Option<FromGroup>,
    kind: EventType,
    event: ScriptEvent,
) {
    let Some(from) = from else {
        return;
    };
    let target = GroupTarget::Group(from.group);
    raise_now(world, GroupEvent::new(kind, target, event));
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVATAR: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    const CRAB: MonsterId = MonsterId(28030301);

    fn sighting(target: Vec3) -> Sighting {
        Sighting {
            target: Some(target),
            monster: Some(CRAB),
            avatar: Some(AVATAR),
            reach: 10.0,
        }
    }

    #[test]
    fn a_monster_within_reach_is_the_prey() {
        let near = sighting(Vec3::new(3.0, 0.0, 4.0));

        assert_eq!(check_target(near), Ok(CRAB));
    }

    #[test]
    fn only_a_missing_avatar_or_a_long_reach_keeps_the_skill() {
        let gone = Sighting { target: None, ..sighting(AVATAR) };
        let alone = Sighting { avatar: None, ..sighting(AVATAR) };
        let far = sighting(Vec3::new(30.0, 0.0, 0.0));
        let lost = sighting(Vec3::new(f32::NAN, 0.0, 0.0));
        let gadget = Sighting { monster: None, ..sighting(AVATAR) };

        let spent = |retcode| Err(Refusal::SpendSkill(retcode));
        let kept = |retcode| Err(Refusal::KeepSkill(retcode));
        assert_eq!(
            check_target(gone),
            spent(Retcode::WIDGET_CAPTURE_ANIMAL_NOT_EXIST)
        );
        assert_eq!(check_target(alone), kept(Retcode::FAIL));
        assert_eq!(check_target(far), kept(Retcode::DISTANCE_LONG));
        assert_eq!(check_target(lost), kept(Retcode::DISTANCE_LONG));
        assert_eq!(
            check_target(gadget),
            spent(Retcode::WIDGET_CAPTURE_ANIMAL_CAN_NOT_CAPTURE)
        );
    }
}
