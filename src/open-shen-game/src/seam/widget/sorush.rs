//! Sorush's flight: the quick use that calls her and seats the player, and everything that ends it.

use open_shen_ecs::prelude::*;
use open_shen_feature_widget::WidgetSlotsChanged;
use open_shen_feature_widget::cooldown::{self, UseOutcome};
use open_shen_feature_widget::slot::active::WidgetActiveFlipped;
use open_shen_feature_widget::use_plan::{WidgetEffect, WidgetUsePlan, apply_use, check_group};
use open_shen_feature_widget::widgets::sorush::{may_stay, widget_of};
use open_shen_proto::game::VehicleInteractReason;
use open_shen_resources::VehicleType;
use open_shen_types::{GadgetId, Retcode, Uid};
use open_shen_world_gadget::vehicle::{
    DRIVER_SEAT, LeavesUnridden, enter, exit_and_leave_it, exit_for, in_enter_reach,
    rider_vehicle_type, riding, take_away,
};
use open_shen_world_gadget::{VehicleSpawn, create_player_vehicle};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::movement::valid_rot;
use tracing::debug;

use super::gadget_of;

pub(super) fn register(r: &mut Registrar) {
    r.on_event(slots_changed);
    r.on_event(active_flipped);
}

/// Pays the plan only once the player sits; a call refused by the world costs the cooldown.
pub(super) fn board(
    world: &mut World,
    ctx: &HandlerCtx,
    plan: WidgetUsePlan,
) -> Result<(), Retcode> {
    let WidgetEffect::BoardVehicle { gadget, pos, rot } = plan.effect else {
        return Err(Retcode::FAIL);
    };

    if ![pos.x, pos.y, pos.z].iter().all(|axis| axis.is_finite()) || !valid_rot(rot) {
        return Err(Retcode::FLOAT_ERROR);
    }

    if ridden(world, ctx.uid).is_some() {
        return Err(Retcode::VEHICLE_SORUSH_NOT_REPLACE);
    }

    let seated = seat_on_new(world, ctx, gadget, Transform { pos, rot });
    if seated.is_err() {
        cooldown::start_and_notify(world, ctx.player, plan.group, UseOutcome::Fail);
        return seated;
    }

    apply_use(world, ctx.player, plan);

    Ok(())
}

/// Everyone near sees her come, so nothing is made for a player who cannot board.
fn seat_on_new(
    world: &mut World,
    ctx: &HandlerCtx,
    gadget_id: GadgetId,
    at: Transform,
) -> Result<(), Retcode> {
    if !in_enter_reach(world, ctx.player, at.pos) {
        return Err(Retcode::DISTANCE_LONG);
    }

    let scene = world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::NOT_IN_WORLD_SCENE)?
        .scene;
    let spawn = VehicleSpawn {
        scene,
        owner: ctx.uid,
        gadget_id,
        pos: at.pos,
        rot: at.rot,
    };
    let sorush = create_player_vehicle(world, spawn).map_err(|error| {
        debug!("{} calls Sorush in vain: {error}", ctx.uid);
        Retcode::FAIL
    })?;
    world.entity_mut(sorush).insert(LeavesUnridden);

    enter(world, sorush, ctx.player, DRIVER_SEAT).map_err(|retcode| {
        take_away(world, sorush);
        Retcode(retcode.0)
    })
}

/// Needs neither the slot nor an area, and shares the call's cooldown group.
pub(super) fn get_off(
    world: &mut World,
    ctx: &HandlerCtx,
    to_boarding_place: bool,
    takes_her_away: bool,
) -> Result<(), Retcode> {
    let sorush = ridden(world, ctx.uid).ok_or(Retcode::VEHICLE_SORUSH_STATE_NOT_MATCH)?;
    let data = world.resource::<GameData>().0.clone();
    let group = gadget_of(world, sorush)
        .and_then(|gadget| widget_of(&data, gadget))
        .map(|config| config.group);
    if let Some(group) = group {
        check_group(world, ctx.player, group)?;
    }

    let reason = if to_boarding_place {
        VehicleInteractReason::USE_WIDGET_TP
    } else {
        VehicleInteractReason::USE_WIDGET_NOT_TP
    };
    let exit = if takes_her_away {
        exit_for
    } else {
        exit_and_leave_it
    };
    exit(world, sorush, ctx.uid, reason).map_err(|retcode| Retcode(retcode.0))?;
    if let Some(group) = group {
        cooldown::start_and_notify(world, ctx.player, group, UseOutcome::Success);
    }

    Ok(())
}

fn slots_changed(world: &mut World, event: &WidgetSlotsChanged) {
    end_where_forbidden(world, event.uid);
}

fn active_flipped(world: &mut World, event: &WidgetActiveFlipped) {
    if !event.is_active {
        end_where_forbidden(world, event.uid);
    }
}

/// Past her area, or with her widget put away, the client offers no way off.
///
/// One a quest called stays the quest's.
fn end_where_forbidden(world: &mut World, uid: Uid) {
    let called = |sorush: &Entity| world.get::<LeavesUnridden>(*sorush).is_some();
    let Some(sorush) = ridden(world, uid).filter(called) else {
        return;
    };

    let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let data = world.resource::<GameData>().0.clone();
    let config = gadget_of(world, sorush).and_then(|gadget| widget_of(&data, gadget));
    if config.is_none_or(|config| may_stay(world, player, &data, &config)) {
        return;
    }

    if let Err(retcode) = exit_for(world, sorush, uid, VehicleInteractReason::DESTORY_VEHCILE) {
        debug!("{uid} stays on Sorush where she may not fly: {retcode:?}");
    }
}

/// The Sorush `uid` rides, a quest's too.
fn ridden(world: &World, uid: Uid) -> Option<Entity> {
    if rider_vehicle_type(world, uid) != Some(VehicleType::Sorush) {
        return None;
    }

    riding(world, uid).map(|(vehicle, _)| vehicle)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_widget::slot::active::{WidgetPlace, WidgetPlaceRead};
    use open_shen_feature_widget::slot::{WidgetSlots, set_slot_req};
    use open_shen_player_core::item::{self, ActionReason};
    use open_shen_proto::Packet;
    use open_shen_proto::game::{
        ActionReasonType, QuickUseWidgetReq, QuickUseWidgetRsp, SetWidgetSlotReq, Vector,
        VehicleInteractRsp, VehicleInteractType, VisionType, WidgetSlotOp, WidgetSorushInfo,
        quick_use_widget_req,
    };
    use open_shen_resources::{
        CdGroupRow, GadgetConfigs, GadgetRow, GadgetTables, ItemTables, MaterialRow, Table,
        VehicleConfig, VehicleStamina, WidgetBusinessType, WidgetOccupyTag, WidgetRow,
        WidgetTables,
    };
    use open_shen_types::{
        AvatarId, DungeonId, EntityCategory, EntityId, Guid, ItemCount, ItemId, ItemType, SceneId,
        Vec3,
    };
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_gadget::Vehicle;
    use open_shen_world_scene::aoi::Visibility;
    use open_shen_world_scene::area::CurrentArea;
    use open_shen_world_scene::authority::AuthorityRule;
    use open_shen_world_scene::entity::{SpawnId, SpawnSpec, VisionContext, spawn_entities};
    use open_shen_world_scene::ids::AreaId;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::team::{CurrentAvatar, OnField};

    use super::*;
    use crate::coop::testing::{self, HOST, NOW};
    use crate::runtime::testing::{fixture_pack, scene_three_preset};

    const WIDGET: ItemId = ItemId(220076);
    const SORUSH: GadgetId = GadgetId(45002001);
    const CD_GROUP: u32 = 36;
    const STANDS_AT: Vec3 = Vec3::new(700.0, 311.0, 6300.0);
    const FACING: Vec3 = Vec3::new(0.0, 221.0, 0.0);
    const COMES_TO: Vec3 = Vec3::new(699.0, 313.0, 6299.0);

    #[derive(Resource)]
    struct InHerArea(bool);

    fn place(world: &World, _: Entity) -> Option<WidgetPlace> {
        let area = if world.resource::<InHerArea>().0 {
            30
        } else {
            27
        };

        Some(WidgetPlace { area, ..WidgetPlace::default() })
    }

    fn sorush_pack() -> open_shen_resources::ResourcePack {
        let widget = WidgetRow {
            material: WIDGET,
            type_name: "MGNMPOBMBOD".to_owned(),
            cd_group: CD_GROUP,
            business_type: WidgetBusinessType::Activity,
            gadget_id: SORUSH,
            tags: vec![WidgetOccupyTag::ActionPanel, WidgetOccupyTag::FlyAttach],
            ..WidgetRow::default()
        };
        let mut widgets: WidgetTables = [widget].into_iter().collect();
        let group = CdGroupRow {
            success_s: 3.0,
            fail_s: 3.0,
            is_under_time_scale: false,
        };
        widgets.cd_groups.insert(CD_GROUP, group);

        let material = MaterialRow {
            id: WIDGET,
            item_type: ItemType::Material,
            stack_limit: 1,
            ..MaterialRow::default()
        };
        let gadget = GadgetRow {
            id: SORUSH,
            json_name: "Sorush_Normal_01".to_owned(),
            gadget_type: "Vehicle".to_owned(),
            ..GadgetRow::default()
        };
        let config = VehicleConfig {
            vehicle_type: VehicleType::Sorush,
            default_level: 30,
            server_buff_id: None,
            stamina: VehicleStamina::default(),
            has_seats: true,
        };

        let mut pack = fixture_pack();
        pack.set_item(ItemTables {
            materials: Table::from_rows("materials", vec![material]).unwrap(),
            ..ItemTables::default()
        });
        pack.set_widget(widgets);
        pack.set_gadget(GadgetTables {
            gadgets: Table::from_rows("gadgets", vec![gadget]).unwrap(),
            configs: GadgetConfigs::default().with_vehicle("Sorush_Normal_01", config),
            ..GadgetTables::default()
        });

        pack
    }

    struct Flight {
        world: World,
        registry: Arc<Registry>,
        player: Entity,
    }

    impl Flight {
        /// `HOST` in the Realm of Farakhkert, the widget in quick use.
        fn new() -> Self {
            let builder = crate::GameBuilder::new()
                .add(open_shen_world_gadget::PLUGIN)
                .add(open_shen_feature_widget::PLUGIN);
            let registry = Arc::new(builder.assemble().unwrap().registry);
            let init = WorldInit {
                owner: HOST,
                kind: WorldKind::Big,
                seed: 1,
                data: Arc::new(sorush_pack()),
                now: NOW,
            };

            let preset = scene_three_preset("");
            let mut world = registry
                .new_world(&init, &|world| preset.insert(world))
                .world;
            let player = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
            field_avatar(&mut world, player);
            world.insert_resource(WidgetPlaceRead(place));
            world.insert_resource(InHerArea(true));

            let line = ItemCount { item: WIDGET, count: 1 };
            let reason = ActionReason::new(ActionReasonType::GM);
            item::grant(&mut world, player, &[line], reason);
            let attach = SetWidgetSlotReq {
                material_id: WIDGET.0,
                op: WidgetSlotOp::ATTACH,
                ..SetWidgetSlotReq::default()
            };
            set_slot_req(&mut world, player, &attach);

            let mut flight = Self { world, registry, player };
            flight.settle();
            testing::sent(&mut flight.world);

            flight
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

        fn wait(&mut self, secs: u64) {
            let now = self.world.resource::<WallClock>().now();
            let later = now.saturating_add(std::time::Duration::from_secs(secs));
            self.world.resource_mut::<WallClock>().set(later);
        }

        fn quick_use(&mut self, info: WidgetSorushInfo) -> i32 {
            let ctx = HandlerCtx {
                uid: HOST,
                player: self.player,
                client_seq: Default::default(),
                sent_ms: None,
            };
            let req = QuickUseWidgetReq {
                param: Some(quick_use_widget_req::Param::SorushInfo(info)),
                ..QuickUseWidgetReq::default()
            };
            let rsp: QuickUseWidgetRsp = super::super::on_quick_use(&mut self.world, &ctx, req);
            self.settle();

            rsp.retcode
        }

        fn stand_in(&mut self, level1: u32) {
            let area = CurrentArea {
                scene: SceneId(3),
                level1: AreaId(level1),
                level2: AreaId(0),
            };
            self.world.entity_mut(self.player).insert(area);
        }

        /// The widget's own check, which runs each second.
        fn check_active(&mut self) {
            self.wait(1);
            fire_due(&mut self.world, &mut |_| {});
            self.settle();
        }

        fn sorushes(&mut self) -> usize {
            let mut vehicles = self.world.query::<&Vehicle>();
            vehicles.iter(&self.world).count()
        }

        fn is_riding(&self) -> bool {
            ridden(&self.world, HOST).is_some()
        }

        fn interacts(&mut self) -> Vec<VehicleInteractRsp> {
            let sent = testing::sent(&mut self.world).into_iter();
            sent.filter_map(|(_, packet)| match packet {
                Packet::VehicleInteractRsp(rsp) => Some(*rsp),
                _ => None,
            })
            .collect()
        }
    }

    fn field_avatar(world: &mut World, player: Entity) {
        let scene = world.get::<ScenePresence>(player).unwrap().scene;
        let avatar = spawn_object(world, player, Guid::new(HOST, 1)).unwrap();
        world
            .entity_mut(avatar)
            .insert(Avatar { avatar_id: AvatarId(10_000_007) });
        let spec = SpawnSpec {
            scene,
            category: EntityCategory::Avatar,
            transform: Transform { pos: STANDS_AT, rot: FACING },
            visibility: Visibility::Always,
            authority: AuthorityRule::Owner(HOST),
            id: SpawnId::Allocate,
        };
        let meet = VisionContext { kind: VisionType::MEET, param: 0 };
        spawn_entities(world, vec![(Some(avatar), spec)], meet).unwrap();
        let weapon_id = EntityId::new(EntityCategory::Weapon, 1).unwrap();
        world
            .entity_mut(avatar)
            .insert((OnField { slot: 0, weapon_id }, CurrentAvatar));
    }

    fn vector(at: Vec3) -> Vector {
        Vector { x: at.x, y: at.y, z: at.z, ..Vector::default() }
    }

    fn call() -> WidgetSorushInfo {
        WidgetSorushInfo {
            pos: Some(vector(COMES_TO)),
            rot: Some(vector(FACING)),
            is_enter_vehicle: true,
            ..WidgetSorushInfo::default()
        }
    }

    fn off(to_boarding_place: bool) -> WidgetSorushInfo {
        WidgetSorushInfo {
            is_can_shot_transfer: to_boarding_place,
            is_destroy_vehicle: true,
            ..WidgetSorushInfo::default()
        }
    }

    #[test]
    fn a_call_seats_the_player_and_names_the_place_they_stood() {
        let mut flight = Flight::new();

        assert_eq!(flight.quick_use(call()), 0);

        assert!(flight.is_riding());
        let interacts = flight.interacts();
        assert_eq!(interacts.len(), 1);
        let seated = &interacts[0];
        assert_eq!(seated.interact_type, VehicleInteractType::IN);
        assert_eq!((seated.gadget_id, seated.vehicle_type), (SORUSH.0, 3));
        assert_eq!(seated.enter_pos, Some(vector(STANDS_AT)));
        assert_eq!(seated.enter_rot, Some(vector(FACING)));
        let (sorush, _) = riding(&flight.world, HOST).unwrap();
        let at = flight.world.get::<Transform>(sorush).unwrap();
        assert_eq!((at.pos, at.rot), (COMES_TO, FACING));
    }

    #[test]
    fn a_second_use_gets_off_with_its_reason_and_she_is_gone() {
        for (to_boarding_place, reason) in [
            (true, VehicleInteractReason::USE_WIDGET_TP),
            (false, VehicleInteractReason::USE_WIDGET_NOT_TP),
        ] {
            let mut flight = Flight::new();
            flight.quick_use(call());
            flight.interacts();
            flight.wait(4);

            assert_eq!(flight.quick_use(off(to_boarding_place)), 0);

            assert!(!flight.is_riding());
            let interacts = flight.interacts();
            let offs: Vec<_> = interacts
                .iter()
                .map(|rsp| (rsp.interact_type, rsp.interact_reason))
                .collect();
            assert_eq!(offs, [(VehicleInteractType::OUT, reason)]);
            assert_eq!(flight.sorushes(), 0);
        }
    }

    #[test]
    fn her_held_skill_leaves_her_there_until_the_next_call() {
        let mut flight = Flight::new();
        flight.quick_use(call());
        flight.wait(4);

        assert_eq!(flight.quick_use(WidgetSorushInfo::default()), 0);

        assert!(!flight.is_riding());
        assert_eq!(flight.sorushes(), 1);
        flight.wait(4);
        assert_eq!(flight.quick_use(call()), 0);
        assert!(flight.is_riding());
        assert_eq!(flight.sorushes(), 1);
    }

    #[test]
    fn crossing_the_border_ends_the_flight_and_forbids_a_call() {
        let mut flight = Flight::new();
        flight
            .world
            .insert_resource(WidgetPlaceRead(super::super::place::widget_place));
        flight.stand_in(30);
        flight.check_active();
        assert_eq!(flight.quick_use(call()), 0);
        flight.check_active();
        assert!(flight.is_riding());

        flight.stand_in(27);
        flight.check_active();

        assert!(!flight.is_riding());
        assert_eq!(flight.sorushes(), 0);
        flight.wait(4);
        assert_eq!(flight.quick_use(call()), Retcode::WIDGET_NOT_ACTIVE.0);
    }

    #[test]
    fn the_place_names_the_dungeon_type_inside_a_dungeon_alone() {
        let mut flight = Flight::new();
        let read = |flight: &Flight| {
            let place = super::super::place::widget_place(&flight.world, flight.player);
            place.unwrap().dungeon_type
        };
        assert_eq!(read(&flight), "");

        testing::into_dungeon(&mut flight.world, flight.player, DungeonKind::Plot);

        let data = flight.world.resource::<GameData>().0.clone();
        let row = data.dungeon().dungeons.get(DungeonId(1)).unwrap();
        assert!(!row.dungeon_type.is_empty());
        assert_eq!(read(&flight), row.dungeon_type);
    }

    #[test]
    fn a_call_and_an_exit_share_one_cooldown() {
        let mut flight = Flight::new();
        flight.quick_use(call());

        flight.wait(2);
        assert_eq!(flight.quick_use(off(false)), Retcode::ITEM_IN_COOLDOWN.0);
        assert!(flight.is_riding());

        flight.wait(2);
        assert_eq!(flight.quick_use(off(false)), 0);
        flight.wait(2);
        assert_eq!(flight.quick_use(call()), Retcode::ITEM_IN_COOLDOWN.0);
        flight.wait(2);
        assert_eq!(flight.quick_use(call()), 0);
    }

    #[test]
    fn a_request_that_does_not_match_the_seat_is_refused() {
        let mut flight = Flight::new();

        assert_eq!(
            flight.quick_use(off(false)),
            Retcode::VEHICLE_SORUSH_STATE_NOT_MATCH.0
        );
        flight.quick_use(call());
        flight.wait(4);
        assert_eq!(
            flight.quick_use(call()),
            Retcode::VEHICLE_SORUSH_NOT_REPLACE.0
        );

        assert!(flight.is_riding());
        assert_eq!(flight.sorushes(), 1);
    }

    #[test]
    fn a_call_from_too_far_away_leaves_no_sorush_behind() {
        let mut flight = Flight::new();
        let far = WidgetSorushInfo { pos: Some(vector(Vec3::ZERO)), ..call() };
        flight
            .world
            .resource_mut::<open_shen_world_gadget::vehicle::VehicleLimits>()
            .enter_m = Some(30.0);

        assert_eq!(flight.quick_use(far), Retcode::DISTANCE_LONG.0);

        assert_eq!(flight.sorushes(), 0);
        let appears = testing::sent(&mut flight.world)
            .into_iter()
            .filter(|(_, packet)| matches!(packet, Packet::SceneEntityAppearNotify(_)));
        assert_eq!(appears.count(), 0, "nobody saw her");
        assert_eq!(flight.quick_use(call()), Retcode::ITEM_IN_COOLDOWN.0);
        flight.wait(4);
        assert_eq!(flight.quick_use(call()), 0);
    }

    #[test]
    fn the_rider_can_still_get_off_with_the_widget_put_away() {
        let mut flight = Flight::new();
        flight.quick_use(call());
        flight.wait(4);
        let player = flight.player;
        let mut slots = flight.world.get_mut::<WidgetSlots>(player).unwrap();
        slots.quick_use = None;

        assert_eq!(flight.quick_use(off(false)), 0);
        assert!(!flight.is_riding());
    }

    #[test]
    fn putting_the_widget_away_ends_the_flight() {
        let mut flight = Flight::new();
        flight.quick_use(call());
        assert!(flight.is_riding());
        let detach = SetWidgetSlotReq {
            material_id: WIDGET.0,
            op: WidgetSlotOp::DETACH,
            ..SetWidgetSlotReq::default()
        };

        set_slot_req(&mut flight.world, flight.player, &detach);
        flight.settle();

        assert!(!flight.is_riding());
        assert_eq!(flight.sorushes(), 0);
    }

    #[test]
    fn a_quest_s_sorush_keeps_her_rider_without_the_widget() {
        let mut flight = Flight::new();
        flight.quick_use(call());
        let (sorush, _) = riding(&flight.world, HOST).unwrap();
        flight.world.entity_mut(sorush).remove::<LeavesUnridden>();
        flight.world.insert_resource(InHerArea(false));
        let flipped = WidgetActiveFlipped { uid: HOST, material: WIDGET, is_active: false };

        emit(&mut flight.world, flipped);
        flight.settle();

        assert!(flight.is_riding());
    }

    #[test]
    fn leaving_her_area_ends_the_flight() {
        let mut flight = Flight::new();
        flight.quick_use(call());
        assert!(flight.is_riding());
        flight.world.insert_resource(InHerArea(false));
        let flipped = WidgetActiveFlipped { uid: HOST, material: WIDGET, is_active: false };

        emit(&mut flight.world, flipped);
        flight.settle();

        assert!(!flight.is_riding());
        assert_eq!(flight.sorushes(), 0);
    }
}
