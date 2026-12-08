//! The miracle ring's world side: placing, delivering, retracting and its reward.

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::widgets::miracle_ring::{
    self as ring, LEASH_CHECK, LEASH_M, MiracleRing, OPEN_STATE, PlacedRing, RingRules, UseSite,
};
use open_shen_player_core::basic::is_open;
use open_shen_player_core::item::{
    self, ActionReason, Cost, EquipLock, Reliquary, Weapon, check_cost, check_equipment_cost,
};
use open_shen_player_watcher::{Step, report_with};
use open_shen_proto::Command;
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, MiracleRingDeliverItemReq, MiracleRingDeliverItemRsp,
    MiracleRingDestroyNotify, MiracleRingDropResultNotify, MiracleRingTakeRewardReq,
    MiracleRingTakeRewardRsp, UseMiracleRingReq, UseMiracleRingRsp, VisionType,
};
use open_shen_resources::{ResourcePack, WatcherTriggerType};
use open_shen_types::{
    EntityId, Guid, ItemCount, ItemId, ItemLimitType, ItemType, Retcode, Uid, Vec3,
};
use open_shen_world_combat::InCombat;
use open_shen_world_gadget::GadgetDieHooks;
use open_shen_world_gadget::gadget::state::set_state;
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, spawn_gadget};
use open_shen_world_gadget::loot::trifle::{
    DropConfig, DropOrigin, drop_origin, spawn_world_drops, split_drops,
};
use open_shen_world_scene::aoi::{SceneSight, ViewHooks};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::{Transform, VisionContext, despawn_entities};
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::team::current_avatar;
use tracing::{debug, warn};

use super::{avatar_pos, retcode};

/// The `miracle_ring_op_type` values of `UseMiracleRingReq`.
const OP_PLACE: u32 = 1;
const OP_RETRACT: u32 = 2;

/// The placed ring's gadget state once something was delivered.
const DELIVERED_STATE: u32 = 201;

const MISS: VisionContext = VisionContext { kind: VisionType::MISS, param: 0 };

/// The gadget answers its owner only.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct RingGadget {
    owner: Uid,
}

/// A retract stays silent, anything else notifies the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destroy {
    Silent,
    Notify,
}

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_use);
    r.on_request(on_deliver_item);
    r.on_request(on_take_reward);
    r.on_event(left_scene);
    r.init_world(|world, _| {
        world.init_resource::<GadgetDieHooks>();
        world.resource_mut::<GadgetDieHooks>().0.push(ring_died);
        world.init_resource::<ViewHooks>();
        world.resource_mut::<ViewHooks>().exited.push(left_view);
    });
}

fn on_use(world: &mut World, ctx: &HandlerCtx, req: UseMiracleRingReq) -> UseMiracleRingRsp {
    UseMiracleRingRsp {
        miracle_ring_op_type: req.miracle_ring_op_type,
        retcode: retcode(use_ring(world, ctx, &req)),
        ..UseMiracleRingRsp::default()
    }
}

/// Checks the use, runs the op, then notifies the material's cooldown.
fn use_ring(world: &mut World, ctx: &HandlerCtx, req: &UseMiracleRingReq) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let rules = RingRules::of(&data);
    let state = state(world, ctx.player);
    let open = is_open(world, ctx.player, OPEN_STATE);
    let site = use_site(world, ctx.player);
    ring::check_use(&state, open, rules.as_ref(), site, now_s(world))?;
    let rules = rules.ok_or(Retcode::FAIL)?;

    match req.miracle_ring_op_type {
        OP_PLACE => {
            let pos = req.pos.as_ref().map(from_vector).unwrap_or_default();
            let rot = req.rot.as_ref().map(from_vector).unwrap_or_default();
            place(world, ctx, &rules, pos, rot)?;
        }
        OP_RETRACT => retract(world, ctx)?,
        op => {
            debug!("miracle ring op {op} from {} is unsupported", ctx.uid);
            return Err(Retcode::FAIL);
        }
    }

    ring::notify_cooldown(world, ctx.player, &rules);

    Ok(())
}

fn use_site(world: &World, player: Entity) -> UseSite {
    let kind = world.get::<ScenePresence>(player).map(|at| at.kind);
    UseSite {
        avatar: avatar_pos(world, player),
        in_scene: kind.is_some(),
        in_dungeon: kind == Some(SceneKind::Dungeon),
    }
}

/// Checks the spot, spawns the ring gadget and records the placed ring.
fn place(
    world: &mut World,
    ctx: &HandlerCtx,
    rules: &RingRules,
    pos: Vec3,
    rot: Vec3,
) -> Result<(), Retcode> {
    let presence = *world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::FAIL)?;
    let state = state(world, ctx.player);
    let fighters = fighters(world, presence.scene);
    let avatar = avatar_pos(world, ctx.player);
    ring::check_place(&state, rules, avatar, pos, &fighters)?;

    let delivered = !state.delivered.is_empty();
    let spawn = GadgetSpawn {
        entity: None,
        scene: presence.scene,
        gadget_id: rules.gadget,
        pos,
        rot,
        born: GadgetBornType::NONE,
        state: if delivered { DELIVERED_STATE } else { 0 },
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };
    let gadget = spawn_gadget(world, spawn).map_err(|error| {
        debug!("miracle ring for {} not spawned: {error}", ctx.uid);
        Retcode::FAIL
    })?;
    let entity_id = world.get::<InScene>(gadget).ok_or(Retcode::FAIL)?.id;

    world
        .entity_mut(gadget)
        .insert(RingGadget { owner: ctx.uid });
    start_leash(world, gadget);
    record_placed(world, ctx.player, PlacedRing { entity_id, pos });

    count(world, ctx.player, WatcherTriggerType::PlaceMiracleRing);

    Ok(())
}

fn record_placed(world: &mut World, player: Entity, placed: PlacedRing) {
    let now = now_s(world);
    let mut entity = world.entity_mut(player);
    let mut state = entity.entry::<MiracleRing>().or_default().into_mut();
    state.placed = Some(placed);
    state.last_use_s = now;
    ring::notify_data(world, player);
}

/// The current avatars in combat in `scene`, the requester's included.
fn fighters(world: &mut World, scene: Entity) -> Vec<Vec3> {
    let mut players = world.query::<(Entity, &ScenePresence)>();
    let in_scene: Vec<Entity> = players
        .iter(world)
        .filter(|(_, at)| at.scene == scene)
        .map(|(player, _)| player)
        .collect();

    in_scene
        .into_iter()
        .filter_map(|player| current_avatar(world, player))
        .filter(|avatar| world.get::<InCombat>(*avatar).is_some())
        .filter_map(|avatar| world.get::<Transform>(avatar).map(|at| at.pos))
        .collect()
}

/// Removes the ring silently and restarts the use cooldown.
fn retract(world: &mut World, ctx: &HandlerCtx) -> Result<(), Retcode> {
    if world.get::<ScenePresence>(ctx.player).is_none() {
        return Err(Retcode::FAIL);
    }

    ring::check_retract(&state(world, ctx.player))?;
    let gadget = ring_gadget(world, ctx.uid).ok_or(Retcode::ENTITY_NOT_EXIST)?;

    destroy(world, ctx.player, Some(gadget), Destroy::Silent);
    let now = now_s(world);
    if let Some(mut state) = world.get_mut::<MiracleRing>(ctx.player) {
        state.last_use_s = now;
    }

    Ok(())
}

/// Despawns the ring gadget and clears the placed ring, telling the owner unless silent.
fn destroy(world: &mut World, player: Entity, gadget: Option<Entity>, how: Destroy) {
    if let Some(gadget) = gadget {
        despawn_entities(world, &[gadget], MISS);
    }

    let old = world
        .get_mut::<MiracleRing>(player)
        .and_then(|mut state| state.placed.take());
    ring::notify_data(world, player);

    if let (Destroy::Notify, Some(old)) = (how, old) {
        let notify = MiracleRingDestroyNotify {
            entity_id: old.entity_id.raw(),
            ..MiracleRingDestroyNotify::default()
        };
        send_to_player(world, player, notify);
    }
}

fn on_deliver_item(
    world: &mut World,
    ctx: &HandlerCtx,
    req: MiracleRingDeliverItemReq,
) -> MiracleRingDeliverItemRsp {
    MiracleRingDeliverItemRsp {
        gadget_entity_id: req.gadget_entity_id,
        op_type: req.op_type,
        gadget_id: req.gadget_id,
        retcode: retcode(deliver(world, ctx, &req)),
        ..MiracleRingDeliverItemRsp::default()
    }
}

/// Checks the delivery, values it, then pays the food and records the delivered tags.
fn deliver(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &MiracleRingDeliverItemReq,
) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let gadget = ring_gadget(world, ctx.uid).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    let rules = RingRules::of(&data);
    let state = state(world, ctx.player);
    let open = is_open(world, ctx.player, OPEN_STATE);
    let entity_id = EntityId::from_raw(req.gadget_entity_id);
    let rules = ring::check_deliver(&state, open, rules.as_ref(), entity_id, now_s(world))?;

    let guids: Vec<Guid> = req
        .food_weapon_guid_list
        .iter()
        .map(|&guid| Guid(guid))
        .collect();
    let weapons = food_equips(world, ctx.player, &data, &guids);
    let items: Vec<ItemCount> = req
        .item_param_list
        .iter()
        .map(|param| ItemCount { item: ItemId(param.item_id), count: param.count })
        .collect();
    let delivery = ring::value_delivery(&data, rules, &weapons, &items)?;

    pay_delivery(world, ctx.player, &guids, &delivery)?;
    if let Some(mut state) = world.get_mut::<MiracleRing>(ctx.player) {
        state.delivered = delivery.tags;
    }
    ring::notify_data(world, ctx.player);
    if let Err(error) = set_state(world, gadget, DELIVERED_STATE) {
        debug!("miracle ring of {} kept its state: {error}", ctx.uid);
    }

    count(
        world,
        ctx.player,
        WatcherTriggerType::MiracleRingDeliverItem,
    );

    Ok(())
}

/// Checks and pays the food weapons and items.
///
/// Nothing is paid unless every check passes.
fn pay_delivery(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
    delivery: &ring::Delivery,
) -> Result<(), Retcode> {
    let reason = ActionReasonType::MIRACLE_RING_REWARD;
    let weapons_paid = (!guids.is_empty())
        .then(|| check_equipment_cost(world, player, guids, reason))
        .transpose()
        .map_err(|code| Retcode(code.0))?;
    let items_paid = (!delivery.items.is_empty())
        .then(|| check_cost(world, player, &Cost(delivery.items.clone()), reason))
        .transpose()
        .map_err(|code| Retcode(code.0))?;
    if delivery.tags.is_empty() {
        return Err(Retcode::FAIL);
    }

    for token in items_paid.into_iter().chain(weapons_paid) {
        item::pay(world, token);
    }

    Ok(())
}

/// Resolves each food guid in request order, before any value is computed.
fn food_equips(
    world: &World,
    player: Entity,
    data: &ResourcePack,
    guids: &[Guid],
) -> Vec<Result<ItemId, Retcode>> {
    let mut seen = BTreeSet::new();
    let mut resolved = Vec::with_capacity(guids.len());
    for &guid in guids {
        if !seen.insert(guid) {
            resolved.push(Err(Retcode::FAIL));
            continue;
        }

        let entity = world
            .get_resource::<GuidIndex>()
            .and_then(|index| index.get(guid))
            .filter(|&entity| owner_of(world, entity).map(|(owner, _)| owner) == Some(player));
        let equip = entity.and_then(|entity| Some((entity, equip_of(world, entity)?)));
        resolved.push(match equip {
            None => Err(Retcode::FAIL),
            Some((entity, (item, kind))) => {
                let locked = world.get::<EquipLock>(entity) == Some(&EquipLock::Locked);
                ring::check_food_equip(data, item, kind, locked)
            }
        });
    }

    resolved
}

fn equip_of(world: &World, entity: Entity) -> Option<(ItemId, ItemType)> {
    if let Some(weapon) = world.get::<Weapon>(entity) {
        return Some((weapon.item_id, ItemType::Weapon));
    }
    let relic = world.get::<Reliquary>(entity)?;

    Some((relic.item_id, ItemType::Reliquary))
}

/// Answers success and does nothing, as the reward is granted when the ring dies.
fn on_take_reward(
    _: &mut World,
    _: &HandlerCtx,
    _: MiracleRingTakeRewardReq,
) -> MiracleRingTakeRewardRsp {
    MiracleRingTakeRewardRsp::default()
}

/// Grants the owner the reward when the ring dies.
fn ring_died(world: &mut World, gadget: Entity) {
    let Some(RingGadget { owner }) = world.get::<RingGadget>(gadget).copied() else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return warn!("miracle ring of {owner} died with its owner gone");
    };

    let own = is_placed(world, player, gadget);
    let result = grant(world, player, owner, gadget);
    let last_take_reward_time = state(world, player).last_take_reward_s;
    let notify = MiracleRingDropResultNotify {
        drop_result: retcode(result),
        last_take_reward_time,
        ..MiracleRingDropResultNotify::default()
    };

    send_to_player(world, player, notify);
    if !own {
        return;
    }

    if let Some(mut state) = world.get_mut::<MiracleRing>(player) {
        state.placed = None;
    }

    ring::notify_data(world, player);
}

fn is_placed(world: &World, player: Entity, gadget: Entity) -> bool {
    let placed = state(world, player).placed.map(|placed| placed.entity_id);
    placed.is_some() && placed == world.get::<InScene>(gadget).map(|at| at.id)
}

/// Rolls the delivered rewards and gives them to the bag, the rest to the ground.
fn grant(world: &mut World, player: Entity, owner: Uid, gadget: Entity) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    if !is_open(world, player, OPEN_STATE) {
        return Err(Retcode::OPEN_STATE_NOT_OPEN);
    }

    if !is_placed(world, player, gadget) {
        return Err(Retcode::ENTITY_NOT_EXIST);
    }

    let state = state(world, player);
    if state.delivered.is_empty() {
        return Err(Retcode::MIRACLE_RING_NOT_DELIVER);
    }

    let rules = RingRules::of(&data).ok_or(Retcode::FAIL)?;
    if rules.drop_count == 0 {
        return Err(Retcode::FAIL);
    }

    let rolled = roll_rewards(world, player, &rules, &state)?;
    let reward = ring::split_reward(&data, &rolled, &rules.add_pack, |item| {
        item::room_for(world, player, item)
    })?;

    let reason = ActionReason::limited(ActionReasonType::MIRACLE_RING_REWARD, REWARD_LIMIT);
    item::grant(world, player, &reward.bag, reason);
    drop_on_ground(world, owner, gadget, &reward.ground);

    let now = now_s(world);
    if let Some(mut state) = world.get_mut::<MiracleRing>(player) {
        state.last_take_reward_s = now;
        state.delivered.clear();
    }

    count(world, player, WatcherTriggerType::MiracleRingTakeReward);

    Ok(())
}

const REWARD_LIMIT: ItemLimitType = ItemLimitType::MIRACLE_RING_REWARD;

/// Rolls one drop per `drop_count`, each picked by the delivered tags.
///
/// One failed roll ends it.
fn roll_rewards(
    world: &mut World,
    player: Entity,
    rules: &RingRules,
    state: &MiracleRing,
) -> Result<Vec<ItemCount>, Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let level = world.get::<PlayerLevel>(player).map_or(1, |level| level.0);
    let mut items = Vec::new();
    for _ in 0..rules.drop_count {
        let drop = {
            let mut rng = world.resource_mut::<WorldRng>();
            ring::roll_drop(&data, rules, &state.delivered, &mut rng)
        };

        let drop = drop.ok_or(Retcode::FAIL)?;
        let rolled = item::roll_drop(world, player, drop, 1, level, REWARD_LIMIT);
        let rolled = rolled.map_err(|error| {
            debug!("miracle ring drop {drop} granted nothing: {error}");
            Retcode::FAIL
        })?;

        items.extend(rolled);
    }

    Ok(items)
}

/// Drops what the bag could not take at the ring.
fn drop_on_ground(world: &mut World, owner: Uid, gadget: Entity, ground: &[ItemCount]) {
    if ground.is_empty() {
        return;
    }

    let reason = ActionReasonType::MIRACLE_RING_REWARD;
    let Some(origin) = drop_origin(world, gadget, owner, reason) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let max_split = world
        .get_resource::<DropConfig>()
        .copied()
        .unwrap_or_default()
        .max_split_count;
    let origin = DropOrigin { item_limit: REWARD_LIMIT, ..origin };
    let drops = split_drops(&data, ground, max_split);
    spawn_world_drops(world, &origin, &drops);
}

/// Leaving the ring's scene takes it with a notify, even when the scene took the gadget first.
fn left_scene(world: &mut World, event: &LeftScene) {
    let gadget = ring_gadget(world, event.uid);
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        if let Some(gadget) = gadget {
            despawn_entities(world, &[gadget], MISS);
        }
        return;
    };

    if gadget.is_none() && state(world, player).placed.is_none() {
        return;
    }

    destroy(world, player, gadget, Destroy::Notify);
}

/// The owner losing sight of the ring takes it.
fn left_view(world: &mut World, uid: Uid, entities: &[Entity]) {
    for &gadget in entities {
        let owned = world.get::<RingGadget>(gadget) == Some(&RingGadget { owner: uid });
        if !owned || !in_sight(world, gadget) {
            continue;
        }

        if let Some(player) = world.resource::<PlayerIndex>().get(uid) {
            destroy(world, player, Some(gadget), Destroy::Notify);
        }
    }
}

/// A despawn takes the gadget out of its scene's sight before the exit hooks run.
fn in_sight(world: &World, gadget: Entity) -> bool {
    world
        .get::<InScene>(gadget)
        .and_then(|at| world.get::<SceneSight>(at.scene))
        .is_some_and(|sight| sight.placement(gadget).is_some())
}

/// The owner's avatar starting a fight takes the ring.
pub(super) fn on_enter_combat(world: &mut World, player: Entity, uid: Uid) {
    let Some(gadget) = ring_gadget(world, uid) else {
        return;
    };
    destroy(world, player, Some(gadget), Destroy::Notify);
}

fn start_leash(world: &mut World, gadget: Entity) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: LEASH_CHECK,
        repeat: Repeat::Every(LEASH_CHECK),
        owner: gadget,
        callback: leash_checked,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        debug!("miracle ring leash not scheduled: {error}");
    }
}

/// An avatar past the leash takes the ring.
///
/// No avatar spares it.
fn leash_checked(world: &mut World, fired: Fired) {
    let Some(RingGadget { owner }) = world.get::<RingGadget>(fired.owner).copied() else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };

    let placed = state(world, player).placed;
    let (Some(placed), Some(avatar)) = (placed, avatar_pos(world, player)) else {
        return;
    };

    let within = placed.pos.distance(avatar) <= LEASH_M;
    if !within {
        destroy(world, player, Some(fired.owner), Destroy::Notify);
    }
}

fn ring_gadget(world: &mut World, uid: Uid) -> Option<Entity> {
    let mut rings = world.query::<(Entity, &RingGadget)>();
    rings
        .iter(world)
        .find(|(_, ring)| ring.owner == uid)
        .map(|(gadget, _)| gadget)
}

fn state(world: &World, player: Entity) -> MiracleRing {
    world
        .get::<MiracleRing>(player)
        .cloned()
        .unwrap_or_default()
}

fn now_s(world: &World) -> u32 {
    (world.resource::<WallClock>().now().0 / 1000) as u32
}

/// Reports one more use of the ring to the watcher trigger.
fn count(world: &mut World, player: Entity, kind: WatcherTriggerType) {
    report_with(world, player, kind, &(), |_, _| Some(Step::Add(1)));
}

fn send_to_player<M: Command>(world: &mut World, player: Entity, message: M) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    send(world, Recipient::Player(uid), message);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use open_shen_proto::Packet;
    use open_shen_resources::{
        ConstValueRow, ConstValues, CountRange, DropEntry, DropRow, DropTables, GadgetRow,
        GadgetTables, ItemTables, MaterialRow, MiracleRingDropRow, MiracleTag, Table, WidgetRow,
        WidgetTables,
    };
    use open_shen_types::{DropId, GadgetId};
    use open_shen_world_combat::HpReason;
    use open_shen_world_gadget::die_by_script;

    use super::*;
    use crate::coop::testing::{self, HOST, NOW};
    use crate::runtime::testing::{fixture_pack, scene_three_preset};

    const RING: ItemId = ItemId(220021);
    const RING_GADGET: GadgetId = GadgetId(70500020);
    const MORA_DROP: DropId = DropId(21200100);
    const ORE: ItemId = ItemId(104011);

    fn const_row(name: &str, value: &str) -> ConstValueRow {
        ConstValueRow {
            name: name.to_owned(),
            value: vec![value.to_owned()],
        }
    }

    /// One roll of the delivered scoin tag's drop, always 3 ore.
    fn ring_pack() -> ResourcePack {
        let consts = vec![
            const_row("CONST_VALUE_MIRACLE_RING_CD", "597600"),
            const_row("CONST_VALUE_MIRACLE_RING_DELIVER_VALUE", "150"),
            const_row("CONST_VALUE_MIRACLE_RING_DROP_COUNT", "1"),
            const_row("CONST_VALUE_MIRACLE_RING_RANDOM_DROP_PROB", "0"),
        ];
        let drops = vec![MiracleRingDropRow { tag: MiracleTag::Scoin, drop_ids: vec![MORA_DROP] }];
        let ore = MaterialRow {
            id: ORE,
            item_type: ItemType::Material,
            stack_limit: 9999,
            ..MaterialRow::default()
        };

        let ring = WidgetRow {
            material: RING,
            type_name: "ConfigWidgetToyMiracleRing".to_owned(),
            cd_group: 13,
            combat_destroy_distance: 40.0,
            create_gadget_id: RING_GADGET,
            ..WidgetRow::default()
        };

        let gadget = GadgetRow { id: RING_GADGET, ..GadgetRow::default() };
        let roll = DropRow {
            id: MORA_DROP,
            random_type: 1,
            entries: vec![DropEntry {
                id: ORE.0,
                count: CountRange::Fixed(3),
                weight: 10_000,
            }],
            ..DropRow::default()
        };

        let mut pack = fixture_pack();
        pack.set_item(ItemTables {
            const_values: ConstValues::from_rows("consts", consts).unwrap(),
            miracle_ring_drops: Table::from_rows("drops", drops).unwrap(),
            materials: Table::from_rows("materials", vec![ore]).unwrap(),
            ..ItemTables::default()
        });

        pack.set_widget([ring].into_iter().collect::<WidgetTables>());
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![gadget]).unwrap(),
            ..GadgetTables::default()
        });

        pack.set_drops(DropTables {
            drops: Table::from_rows("drops", vec![roll]).unwrap(),
            ..DropTables::default()
        });

        pack
    }

    /// `HOST` in scene 3 with a placed ring the scoin tag was delivered to.
    fn charged() -> (World, Arc<Registry>, Entity, Entity) {
        let builder = crate::GameBuilder::new()
            .add(open_shen_world_gadget::PLUGIN)
            .add(open_shen_feature_widget::PLUGIN);
        let registry = Arc::new(builder.assemble().unwrap().registry);
        let init = WorldInit {
            owner: HOST,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(ring_pack()),
            now: NOW,
        };

        let preset = scene_three_preset("");
        let mut world = registry
            .new_world(&init, &|world| preset.insert(world))
            .world;
        let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let scene = world.get::<ScenePresence>(player).unwrap().scene;

        let spawn = GadgetSpawn {
            entity: None,
            scene,
            gadget_id: RING_GADGET,
            pos: Vec3::default(),
            rot: Vec3::default(),
            born: GadgetBornType::NONE,
            state: DELIVERED_STATE,
            interact: Interactable::Enabled,
            owner: None,
            script: None,
            level: 1,
        };

        let gadget = spawn_gadget(&mut world, spawn).unwrap();
        world.entity_mut(gadget).insert(RingGadget { owner: HOST });
        let entity_id = world.get::<InScene>(gadget).unwrap().id;
        let ring = MiracleRing {
            delivered: BTreeMap::from([(MiracleTag::Scoin, 15)]),
            placed: Some(PlacedRing { entity_id, pos: Vec3::default() }),
            ..MiracleRing::default()
        };

        world.entity_mut(player).insert(ring);
        testing::sent(&mut world);

        (world, registry, player, gadget)
    }

    fn settle_world(world: &mut World, registry: &Registry) {
        let mut react = registry.build_react();
        settle(
            world,
            registry.routes(),
            &mut react,
            SettleLimits::default(),
        );
    }

    fn drop_results(sent: &[(Recipient, Packet)]) -> Vec<MiracleRingDropResultNotify> {
        let notifies = sent.iter().filter_map(|(_, packet)| match packet {
            Packet::MiracleRingDropResultNotify(notify) => Some(*notify.clone()),
            _ => None,
        });
        notifies.collect()
    }

    fn data_notifies(
        sent: &[(Recipient, Packet)],
    ) -> Vec<open_shen_proto::game::MiracleRingDataNotify> {
        let notifies = sent.iter().filter_map(|(_, packet)| match packet {
            Packet::MiracleRingDataNotify(notify) => Some(*notify.clone()),
            _ => None,
        });
        notifies.collect()
    }

    #[test]
    fn a_charged_ring_s_death_sends_the_drop_result_and_data_and_grants_the_reward() {
        let (mut world, registry, player, gadget) = charged();

        die_by_script(&mut world, gadget, HpReason::SubKillSelf, 1.0);
        settle_world(&mut world, &registry);

        let sent = testing::sent(&mut world);
        let now = now_s(&world);
        let results = drop_results(&sent);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].drop_result, 0);
        assert_eq!(results[0].last_take_reward_time, now);
        let data = data_notifies(&sent);
        assert_eq!(data.len(), 1);
        assert!(!data[0].is_gadget_created);
        assert_eq!(data[0].last_take_reward_time, now);
        assert_eq!(item::count(&world, player, ORE), 3);
        let ring = state(&world, player);
        assert_eq!(ring.placed, None);
        assert!(ring.delivered.is_empty());
    }

    #[test]
    fn a_view_exit_destroy_takes_the_ring_and_grants_nothing() {
        let (mut world, registry, player, gadget) = charged();
        let entity_id = world.get::<InScene>(gadget).unwrap().id;

        left_view(&mut world, HOST, &[gadget]);
        settle_world(&mut world, &registry);

        let sent = testing::sent(&mut world);
        let destroyed = sent.iter().filter_map(|(_, packet)| match packet {
            Packet::MiracleRingDestroyNotify(notify) => Some(notify.entity_id),
            _ => None,
        });

        assert_eq!(destroyed.collect::<Vec<_>>(), [entity_id.raw()]);
        assert!(drop_results(&sent).is_empty());
        assert_eq!(item::count(&world, player, ORE), 0);
        let ring = state(&world, player);
        assert_eq!(ring.placed, None);
        assert_eq!(ring.delivered, BTreeMap::from([(MiracleTag::Scoin, 15)]));
    }
}
