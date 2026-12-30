//! The Crystalfly Trap's world side: its gadget, the ore put in and the crystal cores taken out.

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::config::WidgetConfig;
use open_shen_feature_widget::kind::WidgetKind;
use open_shen_feature_widget::use_plan::{WidgetEffect, WidgetUsePlan, apply_use};
use open_shen_feature_widget::widgets::wisp_cage::{
    PlacedCage, WispCage, cage_of, check_ores, to_client,
};
use open_shen_player_core::item::{self, ActionReason, check_cost};
use open_shen_proto::game::{
    ActionReasonType, GadgetBornType, WispCageClosePageReq, WispCageClosePageRsp,
    WispCageDataNotify, WispCageDeliverItemReq, WispCageDeliverItemRsp, WispCageDiscardReq,
    WispCageDiscardRsp, WispCageState, WispCageTakeRewardReq, WispCageTakeRewardRsp,
};
use open_shen_resources::ResourcePack;
use open_shen_types::{GadgetId, ItemCount, ItemId, Retcode, SceneId, Uid, Vec3};
use open_shen_world_gadget::gadget::state::set_state;
use open_shen_world_gadget::gadget::{GadgetSpawn, Interactable, spawn_gadget};
use open_shen_world_gadget::interact::{INTERACT_REJECT_FALLBACK_M, InteractDistance};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::despawn_entities;
use open_shen_world_scene::events::{LeftScene, TransferFinished};
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::world::WorldState;
use tracing::{debug, warn};

use super::{DISTANCE_SWEEP, MISS, avatar_pos, check_before_use, gadget_row, retcode, standing};
use crate::login::burst::RANK_WIDGET;

const EMPTY_STATE: u32 = 0;
const WORKING_STATE: u32 = 201;
const FULL_STATE: u32 = 202;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct CageGadget {
    owner: Uid,
}

/// Runtime only: when the running trap is full, armed again on each spawn.
#[derive(Component, Clone, Copy, Debug)]
struct FullTimer(TimerId);

pub(super) fn register(r: &mut Registrar) {
    r.on_request(on_deliver_item);
    r.on_request(on_take_reward);
    r.on_request(on_discard);
    r.on_request(on_close_page);
    r.on_event(left_scene);
    r.on_event(scene_entered);
    r.on_event(clock_rewound);
    r.on_player(PlayerPhase::Spawned, arm);
    r.login_notify(RANK_WIDGET, notify);
}

/// The 7.2 protocol lacks `WispCageTakeRewardReq`, so its client could never empty a full trap.
fn check_client(world: &World, player: Entity) -> Result<(), Retcode> {
    match world.get::<ProtocolVersion>(player) {
        Some(client) if client.0 == "v72" => Err(Retcode::FEATURE_CLOSED),
        _ => Ok(()),
    }
}

/// Puts a new trap down in place of one without ore.
pub(super) fn place(
    world: &mut World,
    ctx: &HandlerCtx,
    in_own_world: bool,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    let WidgetEffect::PlaceWispCage { gadget, pos, rot } = plan.effect else {
        return Err(Retcode::FAIL);
    };

    check_client(world, ctx.player)?;
    if !in_own_world {
        return Err(Retcode::NOT_IN_SELF_SCENE);
    }

    let scene = check_place(world, ctx.player, gadget, pos)?;
    let mut cage = cage_of(world, ctx.player);
    if cage.placed.is_some_and(|placed| placed.full_at.is_some()) {
        return Err(Retcode::FAIL);
    }

    let old = cage_gadget(world, ctx.uid);
    let placed = PlacedCage { scene, pos, rot, full_at: None };
    spawn(world, ctx.player, ctx.uid, gadget, placed)?;
    if let Some(old) = old {
        despawn_entities(world, &[old], MISS);
    }

    cage.placed = Some(placed);
    world.entity_mut(ctx.player).insert(cage);
    apply_use(world, ctx.player, plan);
    notify(world, ctx.player);

    Ok(())
}

/// The scene the trap goes in, within reach of the avatar.
fn check_place(
    world: &World,
    player: Entity,
    gadget: GadgetId,
    pos: Vec3,
) -> Result<SceneId, Retcode> {
    let presence = world.get::<ScenePresence>(player).copied();
    check_before_use(presence.map(|at| at.kind))?;
    let presence = presence.ok_or(Retcode::NOT_IN_WORLD_SCENE)?;
    let tables = world.resource::<GameData>().0.widget();
    let row = tables.gadget(gadget).ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let avatar = avatar_pos(world, player).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let within = pos.distance(avatar) <= row.distance_destroy_distance;

    within
        .then_some(presence.scene_id)
        .ok_or(Retcode::DISTANCE_LONG)
}

fn spawn(
    world: &mut World,
    player: Entity,
    owner: Uid,
    gadget_id: GadgetId,
    placed: PlacedCage,
) -> Result<(), Retcode> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::NOT_IN_WORLD_SCENE)?
        .scene;
    let now = world.resource::<WallClock>().now();
    let state = match placed.state(now) {
        WispCageState::MATERIAL_DELIVERED => WORKING_STATE,
        WispCageState::NOT_TAKE_REWARD => FULL_STATE,
        _ => EMPTY_STATE,
    };

    let spawn = GadgetSpawn {
        entity: None,
        scene,
        gadget_id,
        pos: placed.pos,
        rot: placed.rot,
        born: GadgetBornType::NONE,
        state,
        interact: Interactable::Enabled,
        owner: None,
        script: None,
        level: 1,
    };
    let gadget = spawn_gadget(world, spawn).map_err(|error| {
        debug!("the trap of {owner} is not spawned: {error}");
        Retcode::FAIL
    })?;
    world.entity_mut(gadget).insert(CageGadget { owner });
    start_leash(world, gadget);

    Ok(())
}

fn on_deliver_item(
    world: &mut World,
    ctx: &HandlerCtx,
    req: WispCageDeliverItemReq,
) -> WispCageDeliverItemRsp {
    let ores = req
        .item_param_list
        .iter()
        .map(|param| ItemCount { item: ItemId(param.item_id), count: param.count });

    WispCageDeliverItemRsp {
        retcode: retcode(deliver(world, ctx, ores.collect())),
        ..WispCageDeliverItemRsp::default()
    }
}

/// Takes the ore and sets the trap off.
fn deliver(world: &mut World, ctx: &HandlerCtx, ores: Vec<ItemCount>) -> Result<(), Retcode> {
    check_client(world, ctx.player)?;
    let data = world.resource::<GameData>().0.clone();
    let rules = data.item().wisp_cage_rules.as_ref();
    let rules = rules.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let gadget = cage_in_reach(world, ctx)?;
    let mut cage = cage_of(world, ctx.player);
    let unfed = cage
        .placed
        .as_mut()
        .filter(|placed| placed.full_at.is_none());
    let placed = unfed.ok_or(Retcode::FAIL)?;

    let cost = check_ores(rules, &ores)?;
    let paid = check_cost(world, ctx.player, &cost, ActionReasonType::WISP_CAGE_REWARD);
    item::pay(world, paid.map_err(|retcode| Retcode(retcode.0))?);

    let now = world.resource::<WallClock>().now();
    placed.full_at = Some(now.saturating_add(rules.collect_time));
    cage.last_ores = cost.0;
    world.entity_mut(ctx.player).insert(cage);
    show_state(world, gadget, WORKING_STATE);
    arm(world, ctx.player);
    notify(world, ctx.player);

    Ok(())
}

fn on_take_reward(
    world: &mut World,
    ctx: &HandlerCtx,
    _: WispCageTakeRewardReq,
) -> WispCageTakeRewardRsp {
    WispCageTakeRewardRsp {
        retcode: retcode(take_reward(world, ctx)),
        ..WispCageTakeRewardRsp::default()
    }
}

/// Empties a full trap, which stays and takes ore again.
fn take_reward(world: &mut World, ctx: &HandlerCtx) -> Result<(), Retcode> {
    let data = world.resource::<GameData>().0.clone();
    let rules = data.item().wisp_cage_rules.as_ref();
    let rules = rules.ok_or(Retcode::NOT_FOUND_CONFIG)?;
    let gadget = cage_in_reach(world, ctx)?;
    let now = world.resource::<WallClock>().now();
    let mut cage = cage_of(world, ctx.player);
    let full = cage
        .placed
        .as_mut()
        .filter(|placed| placed.state(now) == WispCageState::NOT_TAKE_REWARD);
    let placed = full.ok_or(Retcode::FAIL)?;

    let reason = ActionReason::new(ActionReasonType::WISP_CAGE_REWARD);
    item::check_grant(world, ctx.player, &rules.rewards, reason)
        .map_err(|retcode| Retcode(retcode.0))?;
    placed.full_at = None;
    world.entity_mut(ctx.player).insert(cage);
    item::grant(world, ctx.player, &rules.rewards, reason);
    show_state(world, gadget, EMPTY_STATE);
    arm(world, ctx.player);
    notify(world, ctx.player);

    Ok(())
}

fn on_discard(world: &mut World, ctx: &HandlerCtx, _: WispCageDiscardReq) -> WispCageDiscardRsp {
    WispCageDiscardRsp {
        retcode: retcode(discard(world, ctx)),
        ..WispCageDiscardRsp::default()
    }
}

/// Takes the trap back from anywhere, the ore in it is lost.
fn discard(world: &mut World, ctx: &HandlerCtx) -> Result<(), Retcode> {
    if cage_of(world, ctx.player).placed.is_none() {
        return Err(Retcode::FAIL);
    }

    remove(world, ctx.player, ctx.uid);

    Ok(())
}

/// The page tells us it closes. Nothing here waits for that.
fn on_close_page(_: &mut World, _: &HandlerCtx, _: WispCageClosePageReq) -> WispCageClosePageRsp {
    WispCageClosePageRsp::default()
}

/// The scene takes the gadget along. A trap with ore in it stays in the save.
fn left_scene(world: &mut World, event: &LeftScene) {
    let gadget = cage_gadget(world, event.uid);
    if let Some(gadget) = gadget {
        despawn_entities(world, &[gadget], MISS);
    }

    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    let Some(placed) = cage_of(world, player).placed else {
        return;
    };

    if placed.full_at.is_none() {
        remove(world, player, event.uid);
    } else if gadget.is_some() {
        notify(world, player);
    }
}

/// Brings the trap back into its scene, in the owner's own world alone.
fn scene_entered(world: &mut World, event: &TransferFinished) {
    let uid = event.uid;
    if world.resource::<WorldState>().owner != uid || cage_gadget(world, uid).is_some() {
        return;
    }

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let here = |placed: &PlacedCage| placed.scene == event.scene_id && placed.full_at.is_some();
    let Some(placed) = cage_of(world, player).placed.filter(here) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let Some(gadget) = cage_gadget_id(&data) else {
        return;
    };

    if spawn(world, player, uid, gadget, placed).is_ok() {
        notify(world, player);
    }
}

fn cage_gadget_id(data: &ResourcePack) -> Option<GadgetId> {
    let mut configs = data.widget().widgets.values().map(WidgetConfig::from_row);

    configs
        .find(|config| config.kind == Some(WidgetKind::WispCage))?
        .gadget
}

/// A running trap keeps the time it had left.
fn clock_rewound(world: &mut World, rewound: &WallClockRewound) {
    let mut cages = world.query::<(Entity, &mut WispCage)>();
    let mut moved = Vec::new();
    for (player, mut cage) in cages.iter_mut(world) {
        let Some(mut placed) = cage.placed else {
            continue;
        };
        let Some(full_at) = placed.full_at else {
            continue;
        };

        placed.full_at = Some(full_at.saturating_sub(rewound.back));
        cage.placed = Some(placed);
        moved.push(player);
    }

    for player in moved {
        arm(world, player);
        notify(world, player);
    }
}

/// Replaces the timer by one at the moment the running trap is full.
fn arm(world: &mut World, player: Entity) {
    let old = world.get::<FullTimer>(player).map(|timer| timer.0);
    if let Some(old) = old {
        cancel(world, old);
        world.entity_mut(player).remove::<FullTimer>();
    }

    let now = world.resource::<WallClock>().now();
    let placed = cage_of(world, player).placed;
    let Some(full_at) = placed
        .and_then(|placed| placed.full_at)
        .filter(|full_at| *full_at > now)
    else {
        return;
    };

    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: full_at.saturating_since(now),
        repeat: Repeat::Once,
        owner: player,
        callback: became_full,
        payload: 0,
    };
    match schedule(world, spec) {
        Ok(id) => {
            world.entity_mut(player).insert(FullTimer(id));
        }
        Err(error) => warn!("the trap's timer is not scheduled: {error}"),
    }
}

fn became_full(world: &mut World, fired: Fired) {
    let player = fired.owner;
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    if let Some(gadget) = uid.and_then(|uid| cage_gadget(world, uid)) {
        show_state(world, gadget, FULL_STATE);
    }

    notify(world, player);
}

fn start_leash(world: &mut World, gadget: Entity) {
    let spec = TimerSpec {
        clock: Clock::Wall,
        delay: DISTANCE_SWEEP,
        repeat: Repeat::Every(DISTANCE_SWEEP),
        owner: gadget,
        callback: leash_checked,
        payload: 0,
    };
    if let Err(error) = schedule(world, spec) {
        debug!("the trap's leash is not scheduled: {error}");
    }
}

/// An owner who walks off leaves no trap without ore behind.
fn leash_checked(world: &mut World, fired: Fired) {
    let Some(CageGadget { owner }) = world.get::<CageGadget>(fired.owner).copied() else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(owner) else {
        return;
    };
    let unfed = |placed: &PlacedCage| placed.full_at.is_none();
    let placed = cage_of(world, player).placed.filter(unfed);
    let found = (
        placed,
        gadget_row(world, fired.owner),
        standing(world, owner),
    );
    let (Some(placed), Some(row), Some(at)) = found else {
        return;
    };

    let beyond = placed.pos.distance(at.pos) > row.distance_destroy_distance;
    if row.is_distance_destroy && beyond {
        remove(world, player, owner);
    }
}

fn remove(world: &mut World, player: Entity, uid: Uid) {
    if let Some(gadget) = cage_gadget(world, uid) {
        despawn_entities(world, &[gadget], MISS);
    }

    let cage = WispCage { placed: None, ..cage_of(world, player) };
    world.entity_mut(player).insert(cage);
    arm(world, player);
    notify(world, player);
}

fn show_state(world: &mut World, gadget: Entity, state: u32) {
    if let Err(error) = set_state(world, gadget, state) {
        debug!("the trap {gadget} kept its state: {error}");
    }
}

/// The trap the player stands at, in the scene they are in.
fn cage_in_reach(world: &mut World, ctx: &HandlerCtx) -> Result<Entity, Retcode> {
    let gadget = cage_gadget(world, ctx.uid).ok_or(Retcode::ENTITY_NOT_EXIST)?;
    let avatar = avatar_pos(world, ctx.player).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    let placed = cage_of(world, ctx.player).placed.ok_or(Retcode::FAIL)?;
    let reach = world
        .get_resource::<InteractDistance>()
        .map_or(INTERACT_REJECT_FALLBACK_M, |distance| distance.reject_m);
    let within = placed.pos.distance(avatar) <= reach;

    within.then_some(gadget).ok_or(Retcode::DISTANCE_LONG)
}

fn cage_gadget(world: &mut World, uid: Uid) -> Option<Entity> {
    let mut cages = world.query::<(Entity, &CageGadget)>();

    cages
        .iter(world)
        .find(|(_, cage)| cage.owner == uid)
        .map(|(gadget, _)| gadget)
}

fn notify(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };

    let gadget = cage_gadget(world, uid);
    let entity_id = gadget.and_then(|gadget| world.get::<InScene>(gadget).map(|at| at.id));
    let now = world.resource::<WallClock>().now();
    let data = to_client(&cage_of(world, player), entity_id, now);
    let notify = WispCageDataNotify {
        wisp_cage_data: Some(data),
        ..WispCageDataNotify::default()
    };

    send(world, Recipient::Player(uid), notify);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::Duration;

    use open_shen_proto::Packet;
    use open_shen_proto::game::{ItemParam, WidgetCreateLocationInfo, WidgetCreatorInfo};
    use open_shen_proto::game::{WidgetDoBagReq, WispCageData, widget_do_bag_req::OpInfo};
    use open_shen_resources::{
        CdGroupRow, GadgetRow, GadgetTables, ItemTables, MaterialRow, Table, WidgetGadgetRow,
        WidgetRow, WidgetTables, WispCageRules,
    };
    use open_shen_types::ItemType;
    use open_shen_world_gadget::GadgetStateComp;
    use open_shen_world_scene::enter::TransferReason;
    use open_shen_world_scene::entity::Transform;
    use open_shen_world_scene::kind::SceneKind;

    use super::super::testing::field_avatar;
    use super::*;
    use crate::coop::testing::{self, GUEST, HOST, NOW};
    use crate::runtime::testing::{fixture_pack, scene_three_preset};

    const TRAP: ItemId = ItemId(220088);
    const TRAP_GADGET: GadgetId = GadgetId(70500055);
    const IRON: ItemId = ItemId(101001);
    const CORE: ItemId = ItemId(100085);
    const CD_GROUP: u32 = 41;
    const WEEK: Duration = Duration::from_secs(604_800);
    const DAY: Duration = Duration::from_secs(86_400);
    const SECOND: Duration = Duration::from_secs(1);
    const STACK: u32 = 9999;
    const STANDS_AT: Vec3 = Vec3::new(700.0, 311.0, 6300.0);
    const PUT_AT: Vec3 = Vec3::new(701.0, 311.0, 6300.0);

    fn trap_widgets() -> WidgetTables {
        let widget = WidgetRow {
            material: TRAP,
            type_name: "NBCLJEHMLFN".to_owned(),
            gadget_id: TRAP_GADGET,
            cd_group: CD_GROUP,
            ..WidgetRow::default()
        };
        let mut widgets: WidgetTables = [widget].into_iter().collect();
        let group = CdGroupRow {
            success_s: 5.0,
            fail_s: 0.0,
            is_under_time_scale: false,
        };
        widgets.cd_groups.insert(CD_GROUP, group);
        let row = WidgetGadgetRow {
            is_distance_destroy: true,
            distance_destroy_distance: 80.0,
            ..WidgetGadgetRow::default()
        };
        widgets.gadgets.insert(TRAP_GADGET, row);

        widgets
    }

    fn trap_pack() -> ResourcePack {
        let material = |id| MaterialRow {
            id,
            item_type: ItemType::Material,
            stack_limit: STACK,
            ..MaterialRow::default()
        };
        let materials = [TRAP, IRON, CORE].map(material).into();
        let rules = WispCageRules {
            energy_by_ore: HashMap::from([(IRON, 10)]),
            needed_energy: 300,
            collect_time: WEEK,
            rewards: vec![ItemCount { item: CORE, count: 15 }],
        };

        let gadget = GadgetRow { id: TRAP_GADGET, ..GadgetRow::default() };
        let mut pack = fixture_pack();
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", materials).unwrap(),
            wisp_cage_rules: Some(rules),
            ..ItemTables::default()
        });
        pack.set_widget(trap_widgets());
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![gadget]).unwrap(),
            ..GadgetTables::default()
        });

        pack
    }

    struct Field {
        world: World,
        registry: Arc<Registry>,
        player: Entity,
        avatar: Entity,
    }

    impl Field {
        /// `HOST` in their own open world with the trap and 30 iron.
        fn new() -> Self {
            let builder = crate::GameBuilder::new()
                .add(open_shen_world_gadget::PLUGIN)
                .add(open_shen_feature_widget::PLUGIN);
            let registry = Arc::new(builder.assemble().unwrap().registry);
            let init = WorldInit {
                owner: HOST,
                kind: WorldKind::Big,
                seed: 1,
                data: Arc::new(trap_pack()),
                now: NOW,
            };

            let preset = scene_three_preset("");
            let mut world = registry
                .new_world(&init, &|world| preset.insert(world))
                .world;
            let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            let at = Transform { pos: STANDS_AT, rot: Vec3::ZERO };
            let avatar = field_avatar(&mut world, player, at);

            let mut field = Self { world, registry, player, avatar };
            field.give(TRAP, 1);
            field.give(IRON, 30);

            field
        }

        fn give(&mut self, item: ItemId, count: u32) {
            let reason = ActionReason::new(ActionReasonType::GM);
            let line = ItemCount { item, count };
            item::grant(&mut self.world, self.player, &[line], reason);
            self.settle();
            testing::sent(&mut self.world);
        }

        fn set_scene_kind(&mut self, kind: SceneKind) {
            let mut presence = self.world.get_mut::<ScenePresence>(self.player);
            presence.as_mut().expect("the player is in a scene").kind = kind;
        }

        fn ctx(&self) -> HandlerCtx {
            HandlerCtx {
                uid: HOST,
                player: self.player,
                client_seq: Default::default(),
                sent_ms: None,
            }
        }

        fn settle(&mut self) {
            let mut react = self.registry.build_react();
            settle(
                &mut self.world,
                self.registry.routes(),
                &mut react,
                SettleLimits::default(),
            );
        }

        fn wait(&mut self, delay: Duration) {
            let now = self.world.resource::<WallClock>().now();
            let later = now.saturating_add(delay);
            self.world.resource_mut::<WallClock>().set(later);
            fire_due(&mut self.world, &mut |_| {});
            self.settle();
        }

        fn put_down(&mut self) -> i32 {
            let location = WidgetCreateLocationInfo {
                pos: Some(to_vector(PUT_AT)),
                ..WidgetCreateLocationInfo::default()
            };
            let creator = WidgetCreatorInfo {
                location_info: Some(location),
                ..WidgetCreatorInfo::default()
            };
            let req = WidgetDoBagReq {
                material_id: TRAP.0,
                op_info: Some(OpInfo::WidgetCreatorInfo(creator)),
                ..WidgetDoBagReq::default()
            };
            let ctx = self.ctx();
            let rsp = super::super::on_do_bag(&mut self.world, &ctx, req);
            self.settle();

            rsp.retcode
        }

        fn feed(&mut self, count: u32) -> i32 {
            let ore = ItemParam { item_id: IRON.0, count, ..ItemParam::default() };
            let req = WispCageDeliverItemReq {
                item_param_list: vec![ore],
                ..WispCageDeliverItemReq::default()
            };
            let ctx = self.ctx();
            let rsp = on_deliver_item(&mut self.world, &ctx, req);
            self.settle();

            rsp.retcode
        }

        fn empty(&mut self) -> i32 {
            let req = WispCageTakeRewardReq::default();
            let ctx = self.ctx();
            let rsp = on_take_reward(&mut self.world, &ctx, req);
            self.settle();

            rsp.retcode
        }

        fn leave_and_come_back(&mut self) {
            let scene_id = SceneId(3);
            emit(&mut self.world, LeftScene { uid: HOST, scene_id });
            self.settle();
            assert_eq!(self.gadget_state(), None);

            let reason = TransferReason::TransPoint;
            emit(
                &mut self.world,
                TransferFinished { uid: HOST, scene_id, reason },
            );
            self.settle();
        }

        fn gadget_state(&mut self) -> Option<u32> {
            let gadget = cage_gadget(&mut self.world, HOST)?;
            self.world
                .get::<GadgetStateComp>(gadget)
                .map(|state| state.0)
        }

        /// The last the client was told of its trap.
        fn told(&mut self) -> WispCageData {
            let sent = testing::sent(&mut self.world).into_iter().rev();
            let mut told = sent.filter_map(|(_, packet)| match packet {
                Packet::WispCageDataNotify(notify) => notify.wisp_cage_data,
                _ => None,
            });

            told.next().expect("news of the trap")
        }

        fn count(&self, item: ItemId) -> u64 {
            item::count(&self.world, self.player, item).into()
        }
    }

    #[test]
    fn a_trap_runs_on_ore_for_its_time_and_gives_its_cores_once() {
        let mut field = Field::new();

        assert_eq!(field.put_down(), 0);
        assert_eq!(field.told().state, WispCageState::CREATED);
        assert_eq!(field.gadget_state(), Some(0));

        assert_eq!(field.feed(29), Retcode::ITEM_COUNT_NOT_ENOUGH.0);
        assert_eq!(field.feed(30), 0);
        let told = field.told();
        assert_eq!(told.state, WispCageState::MATERIAL_DELIVERED);
        assert_eq!(
            u64::from(told.collect_finish_time),
            (NOW.0 / 1000) + WEEK.as_secs()
        );
        assert_ne!(told.gadget_entity_id, 0);
        assert_eq!(field.count(IRON), 0);
        assert_eq!(field.gadget_state(), Some(WORKING_STATE));
        assert_eq!(field.empty(), Retcode::FAIL.0);

        field.wait(WEEK);
        assert_eq!(field.put_down(), Retcode::FAIL.0);
        assert_eq!(field.told().state, WispCageState::NOT_TAKE_REWARD);
        assert_eq!(field.gadget_state(), Some(FULL_STATE));

        assert_eq!(field.empty(), 0);
        assert_eq!(field.count(CORE), 15);
        let told = field.told();
        assert_eq!(told.state, WispCageState::CREATED);
        assert_eq!(told.last_used_material_list[0].item_id, IRON.0);
        assert_eq!(field.empty(), Retcode::FAIL.0);
        assert_eq!(field.count(CORE), 15);
    }

    fn just_emptied() -> Field {
        let mut field = Field::new();
        field.put_down();
        field.feed(30);
        field.wait(WEEK);
        assert_eq!(field.empty(), 0);

        field
    }

    #[test]
    fn an_emptied_trap_stays_where_it_is_for_another_week_of_ore() {
        let mut field = just_emptied();
        assert_eq!(field.gadget_state(), Some(0));

        field.give(IRON, 30);
        assert_eq!(field.feed(30), 0);
        assert_eq!(field.gadget_state(), Some(WORKING_STATE));

        field.wait(WEEK);
        assert_eq!(field.gadget_state(), Some(FULL_STATE));
        assert_eq!(field.empty(), 0);
        assert_eq!(field.count(CORE), 30);
    }

    #[test]
    fn a_trap_emptied_the_moment_it_fills_does_not_glow_afterwards() {
        let mut field = Field::new();
        field.put_down();
        field.feed(30);
        let full_at = NOW.saturating_add(WEEK);
        field.world.resource_mut::<WallClock>().set(full_at);

        assert_eq!(field.empty(), 0);
        field.wait(Duration::ZERO);

        assert_eq!(field.gadget_state(), Some(0));
    }

    #[test]
    fn an_emptied_trap_goes_with_its_scene_like_one_never_fed() {
        let mut field = just_emptied();

        field.leave_and_come_back();

        assert_eq!(field.gadget_state(), None);
        assert_eq!(field.told().state, WispCageState::NOT_EXIST);
    }

    #[test]
    fn cores_the_bag_has_no_room_for_stay_in_the_trap() {
        let mut field = Field::new();
        field.put_down();
        field.feed(30);
        field.wait(WEEK);
        field.give(CORE, STACK - 14);

        assert_eq!(field.empty(), Retcode::ITEM_EXCEED_LIMIT.0);
        assert_eq!(field.count(CORE), u64::from(STACK - 14));
        assert_eq!(field.gadget_state(), Some(FULL_STATE));
        let kept = cage_of(&field.world, field.player).placed;
        assert!(kept.is_some_and(|placed| placed.full_at.is_some()));
    }

    #[test]
    fn a_7_2_client_neither_places_nor_feeds_a_trap_it_could_never_empty() {
        let mut field = Field::new();
        let play_on = |field: &mut Field, name: &str| {
            let client = ProtocolVersion(name.to_owned());
            field.world.entity_mut(field.player).insert(client);
        };

        play_on(&mut field, "v72");
        assert_eq!(field.put_down(), Retcode::FEATURE_CLOSED.0);
        assert_eq!(field.gadget_state(), None);

        play_on(&mut field, "v73");
        assert_eq!(field.put_down(), 0);
        play_on(&mut field, "v72");
        assert_eq!(field.feed(30), Retcode::FEATURE_CLOSED.0);
        assert_eq!(field.count(IRON), 30);
    }

    #[test]
    fn the_7_2_protocol_still_lacks_the_request_that_empties_a_trap() {
        const V72: &str =
            include_str!("../../../../../crates/open-shen-proto/v72/proto/cmd_misc.proto");
        const V73: &str =
            include_str!("../../../../../crates/open-shen-proto/v73/proto/cmd_misc.proto");

        assert!(!V72.contains("message WispCageTakeRewardReq"));
        assert!(V73.contains("message WispCageTakeRewardReq"));
    }

    #[test]
    fn a_trap_is_placed_in_the_open_world_of_its_owner_alone() {
        let mut in_realm = Field::new();
        in_realm.set_scene_kind(SceneKind::HomeWorld);
        assert_eq!(in_realm.put_down(), Retcode::NOT_IN_SELF_SCENE.0);

        let mut in_domain = Field::new();
        in_domain.set_scene_kind(SceneKind::Dungeon);
        assert_eq!(in_domain.put_down(), Retcode::NOT_IN_WORLD_SCENE.0);

        let mut visiting = Field::new();
        visiting.world.resource_mut::<WorldState>().owner = GUEST;
        assert_eq!(visiting.put_down(), Retcode::NOT_IN_SELF_SCENE.0);
    }

    #[test]
    fn a_running_trap_does_not_follow_its_owner_into_another_world() {
        let mut field = Field::new();
        field.put_down();
        field.feed(30);
        field.world.resource_mut::<WorldState>().owner = GUEST;

        field.leave_and_come_back();

        assert_eq!(field.gadget_state(), None);
        let running = WispCageState::MATERIAL_DELIVERED;
        assert_eq!(field.told().state, running);
    }

    #[test]
    fn a_guest_can_do_nothing_with_the_trap_of_its_host() {
        let mut field = Field::new();
        let registry = field.registry.clone();
        let guest = testing::player(&mut field.world, &registry, GUEST, SceneKind::BigWorld);
        field.put_down();
        field.feed(30);
        field.wait(WEEK);
        let ctx = HandlerCtx { uid: GUEST, player: guest, ..field.ctx() };
        let world = &mut field.world;

        let feed = on_deliver_item(world, &ctx, WispCageDeliverItemReq::default());
        let empty = on_take_reward(world, &ctx, WispCageTakeRewardReq::default());
        let discard = on_discard(world, &ctx, WispCageDiscardReq::default());

        let none = Retcode::ENTITY_NOT_EXIST.0;
        assert_eq!((feed.retcode, empty.retcode), (none, none));
        assert_eq!(discard.retcode, Retcode::FAIL.0);
        assert_eq!(field.gadget_state(), Some(FULL_STATE));
        assert_eq!(field.empty(), 0);
    }

    #[test]
    fn a_clock_set_back_leaves_a_running_trap_the_time_it_had() {
        let mut field = Field::new();
        field.put_down();
        field.feed(30);
        field.wait(DAY);

        rewind_wall_clock(&mut field.world, NOW);
        field.settle();

        let ends = NOW.0 / 1000 + (WEEK - DAY).as_secs();
        assert_eq!(u64::from(field.told().collect_finish_time), ends);
        field.wait(WEEK - DAY - SECOND);
        assert_eq!(field.gadget_state(), Some(WORKING_STATE));
        field.wait(SECOND);
        assert_eq!(field.gadget_state(), Some(FULL_STATE));
    }

    #[test]
    fn a_running_trap_from_the_save_is_told_at_login_and_when_it_is_full() {
        let mut field = Field::new();
        let placed = PlacedCage {
            scene: SceneId(3),
            pos: PUT_AT,
            rot: Vec3::ZERO,
            full_at: Some(NOW.saturating_add(DAY)),
        };
        let cage = WispCage { placed: Some(placed), last_ores: Vec::new() };
        field.world.entity_mut(field.player).insert(cage);

        let registry = field.registry.clone();
        registry.run_player_hooks(&mut field.world, PlayerPhase::Spawned, field.player);
        testing::sent(&mut field.world);
        registry.run_login_burst(&mut field.world, field.player);
        let running = WispCageState::MATERIAL_DELIVERED;
        assert_eq!(field.told().state, running);

        field.wait(DAY);
        assert_eq!(field.told().state, WispCageState::NOT_TAKE_REWARD);
    }

    #[test]
    fn a_running_trap_waits_in_its_scene_and_one_without_ore_does_not() {
        let mut unfed = Field::new();
        unfed.put_down();
        unfed.leave_and_come_back();
        assert_eq!(unfed.gadget_state(), None);
        assert_eq!(unfed.told().state, WispCageState::NOT_EXIST);

        let mut fed = Field::new();
        fed.put_down();
        fed.feed(30);
        fed.leave_and_come_back();
        assert_eq!(fed.gadget_state(), Some(WORKING_STATE));

        fed.wait(WEEK);
        fed.leave_and_come_back();
        assert_eq!(fed.gadget_state(), Some(FULL_STATE));
        assert_eq!(fed.empty(), 0);
    }

    #[test]
    fn an_owner_far_off_loses_a_trap_without_ore_and_cannot_empty_a_full_one() {
        let far = Transform {
            pos: Vec3::new(900.0, 311.0, 6300.0),
            rot: Vec3::ZERO,
        };
        let mut unfed = Field::new();
        unfed.put_down();
        unfed.world.entity_mut(unfed.avatar).insert(far);
        unfed.wait(DISTANCE_SWEEP);
        assert_eq!(unfed.gadget_state(), None);

        let mut fed = Field::new();
        fed.put_down();
        fed.feed(30);
        fed.world.entity_mut(fed.avatar).insert(far);
        fed.wait(WEEK);
        assert_eq!(fed.gadget_state(), Some(FULL_STATE));
        assert_eq!(fed.empty(), Retcode::DISTANCE_LONG.0);
        assert_eq!(fed.count(CORE), 0);
    }

    #[test]
    fn a_trap_taken_back_keeps_the_ore_and_may_be_placed_anew() {
        let mut field = Field::new();
        let discard = |field: &mut Field| {
            let req = WispCageDiscardReq::default();
            let ctx = field.ctx();
            let rsp = on_discard(&mut field.world, &ctx, req);
            rsp.retcode
        };
        assert_eq!(discard(&mut field), Retcode::FAIL.0);
        field.put_down();
        field.feed(30);

        assert_eq!(discard(&mut field), 0);

        assert_eq!(field.told().state, WispCageState::NOT_EXIST);
        assert_eq!((field.gadget_state(), field.count(IRON)), (None, 0));
        field.wait(WEEK);
        assert_eq!(field.put_down(), 0);
        assert_eq!(field.told().state, WispCageState::CREATED);
    }
}
