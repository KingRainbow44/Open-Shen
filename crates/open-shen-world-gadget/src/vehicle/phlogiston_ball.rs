//! 7.2's `HumanDragonCollabPickPhlogistonBallMixin`: a drawn-in ball refills its saurian.

use open_shen_ecs::prelude::*;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, ItemUseOp, MixinParams};
use open_shen_types::{EntityId, GadgetId, Uid};
use open_shen_world_ability::{
    ExecCtx, ExecError, MixinSlot, PhlogistonChange, PhlogistonOverflow, VehiclePhlogistonChanged,
};
use open_shen_world_scene::aoi::Visibility;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::gadget::Gadget;
use crate::loot::trifle::{Trifle, pick_up};
use crate::vehicle::operate::operating;
use crate::vehicle::{DRIVER_SEAT, Vehicle, on_phlogiston_changed, riding};

/// Built on an assumed answer: the ball item's param onto the saurian the sender drives.
pub(crate) fn pick_ball(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let AbilityData::AbilityMixinHumanDragonCollabPickPhlogistonBall(payload) = ctx.payload else {
        debug!("{}: phlogiston ball pick without its payload", ctx.entity);
        return Ok(());
    };

    let MixinParams::PickPhlogistonBall(params) = mixin.params else {
        debug!(
            "{}: phlogiston ball pick on a mixin without its gadget",
            ctx.entity
        );
        return Ok(());
    };

    let Some(uid) = ctx.sender else {
        return Ok(());
    };

    let Some(saurian) = refilled_saurian(world, uid) else {
        debug!("{uid}: phlogiston ball pick while driving or operating no saurian, refused");
        return Ok(());
    };

    let id = payload.ball_entity_id;
    let named = EntityId::from_raw(id);
    let Some((ball, amount)) = phlogiston_ball(world, saurian, named, params.ball_gadget, uid)
    else {
        debug!("{uid}: entity {id} is none of its phlogiston balls, pick refused");
        return Ok(());
    };

    pick_up(world, ball);

    let change = VehiclePhlogistonChanged {
        vehicle: saurian,
        change: PhlogistonChange::By(amount),
        overflow: PhlogistonOverflow::Dropped,
    };

    on_phlogiston_changed(world, &change);

    Ok(())
}

/// The vehicle `uid` drives, else the one it operates, if it holds its own phlogiston.
fn refilled_saurian(world: &World, uid: Uid) -> Option<Entity> {
    let vehicle = match riding(world, uid) {
        Some((vehicle, DRIVER_SEAT)) => vehicle,
        _ => operating(world, uid)?,
    };
    world.get::<Vehicle>(vehicle)?.cur_phlogiston?;

    Some(vehicle)
}

/// The trifle `id` names in the saurian's scene, if `uid`'s ball of `gadget`, and its refill.
fn phlogiston_ball(
    world: &World,
    saurian: Entity,
    id: EntityId,
    gadget: GadgetId,
    uid: Uid,
) -> Option<(Entity, f32)> {
    let scene = world.get::<InScene>(saurian)?.scene;
    let ball = entity_by_id(world, scene, id)?;
    let item = world.get::<Trifle>(ball)?.item;
    if world.get::<Gadget>(ball)?.gadget_id != gadget {
        return None;
    }

    let owner = match world.get::<Visibility>(ball)? {
        Visibility::OwnerOnly { uid, .. } => *uid,
        _ => return None,
    };

    if owner != uid {
        return None;
    }

    let data = &world.resource::<GameData>().0;
    let item_use = data.item().materials.get(item.item)?.item_use.first()?;
    if item_use.use_op != ItemUseOp::AddPhlogiston {
        return None;
    }

    let per_ball: f32 = item_use.use_param.first()?.trim().parse().ok()?;

    Some((ball, per_ball * item.count as f32))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{
        AbilityMixinHumanDragonCollabPickPhlogistonBall, ActionReasonType, GadgetBornType,
        VehiclePhlogistonNotify,
    };
    use open_shen_resources::{ConfigTypeName, MixinKind, MixinParams, PickPhlogistonBallParams};
    use open_shen_types::{GadgetId, ItemCount, ItemId, ItemLimitType, UnixMillis, Vec3};
    use open_shen_world_ability::{InstancedAbilityId, MixinSource};

    use super::*;
    use crate::loot::trifle::{DropOrigin, spawn_trifle};
    use crate::testing::{
        GUEST, Harness, OWNER, PARTICLE, PHLOGISTON_BALL, PHLOGISTON_BALL_DROP, PHLOGISTON_FOOD,
        ROBOT_VACUUM, SKIFF, operated_by, phlogiston_pack,
    };
    use crate::vehicle::operate::set_operator;
    use crate::vehicle::{Rider, VehicleSpawn, create_player_vehicle};

    const AT: Vec3 = Vec3::new(150.0, 0.0, 150.0);

    struct Stage {
        harness: Harness,
        scene: Entity,
        skiff: Entity,
    }

    impl Stage {
        /// Both players in the big world, the owner driving a skiff holding `held` phlogiston.
        fn new(held: f32) -> Self {
            let mut harness = Harness::with_data(&[], phlogiston_pack(&["Skiff_Normal_01"]));
            let scene = harness.big_world();
            harness.add_guest();
            harness.enter(OWNER, scene, AT);
            harness.enter(GUEST, scene, AT);

            let mut stage = Self { harness, scene, skiff: Entity::PLACEHOLDER };
            stage.skiff = stage.vehicle(SKIFF, OWNER);
            stage.vehicle_mut(stage.skiff).cur_phlogiston = Some(held);
            stage.harness.settle();
            stage.harness.sent_kinds();

            stage
        }

        fn vehicle(&mut self, gadget_id: GadgetId, driver: Uid) -> Entity {
            let spawn = VehicleSpawn {
                scene: self.scene,
                owner: OWNER,
                gadget_id,
                pos: AT,
                rot: Vec3::ZERO,
            };
            let vehicle = create_player_vehicle(&mut self.harness.world, spawn).unwrap();
            let rider = Rider {
                uid: driver,
                entered_at: UnixMillis(0),
                returns_to: None,
            };
            self.vehicle_mut(vehicle).seats.insert(DRIVER_SEAT, rider);

            vehicle
        }

        fn vehicle_mut(&mut self, vehicle: Entity) -> Mut<'_, Vehicle> {
            self.harness.world.get_mut::<Vehicle>(vehicle).unwrap()
        }

        fn ball(&mut self, item: ItemId, owner: Uid) -> u32 {
            let origin = DropOrigin {
                scene: self.scene,
                pos: AT,
                rot: Vec3::ZERO,
                source: EntityId::from_raw(0),
                born: GadgetBornType::IN_AIR,
                owner,
                reason: ActionReasonType::ABILITY,
                item_limit: ItemLimitType::NONE,
                room: 0,
            };

            let ball = ItemCount { item, count: 1 };
            let ball = spawn_trifle(&mut self.harness.world, &origin, ball, false, None).unwrap();
            self.harness.settle();
            self.harness.sent_kinds();

            self.harness.entity_id(ball).raw()
        }

        /// What the pick told whom: each `VehiclePhlogistonNotify`'s recipient and value.
        fn pick(&mut self, sender: Uid, saurian: Entity, ball_entity_id: u32) -> Vec<(Uid, f32)> {
            let payload = AbilityData::AbilityMixinHumanDragonCollabPickPhlogistonBall(
                AbilityMixinHumanDragonCollabPickPhlogistonBall {
                    ball_entity_id,
                    ..AbilityMixinHumanDragonCollabPickPhlogistonBall::default()
                },
            );
            let ctx = ExecCtx {
                entity: saurian,
                caster: saurian,
                target: saurian,
                ability: InstancedAbilityId(1),
                modifier: None,
                payload: &payload,
                sender: Some(sender),
            };

            let kind = MixinKind::HumanDragonCollabPickPhlogistonBall;
            let params = PickPhlogistonBallParams { ball_gadget: PHLOGISTON_BALL_DROP };
            let mixin = ConfigMixin {
                kind,
                type_name: ConfigTypeName(kind.type_name().into()),
                predicates: Vec::new(),
                params: MixinParams::PickPhlogistonBall(params),
            };

            let slot = MixinSlot {
                source: MixinSource::Ability(InstancedAbilityId(1)),
                local_id: 1,
            };

            pick_ball(&mut self.harness.world, &ctx, &mixin, slot).unwrap();
            self.harness.settle();

            let told = self.harness.sent::<VehiclePhlogistonNotify>();

            told.into_iter()
                .map(|(to, notify)| {
                    let Recipient::Player(uid) = to else {
                        panic!("told {to:?}");
                    };
                    assert_eq!(notify.entity_id, self.harness.entity_id(saurian).raw());

                    (uid, notify.cur_phlogiston)
                })
                .collect()
        }

        fn held(&self, vehicle: Entity) -> Option<f32> {
            self.harness.world.get::<Vehicle>(vehicle)?.cur_phlogiston
        }

        fn present(&self, ball_entity_id: u32) -> bool {
            let id = EntityId::from_raw(ball_entity_id);
            entity_by_id(&self.harness.world, self.scene, id).is_some()
        }
    }

    #[test]
    fn a_pick_refills_the_driven_saurian_by_the_ball_items_param_and_takes_the_ball() {
        let mut stage = Stage::new(12.5);
        let ball = stage.ball(PHLOGISTON_BALL, OWNER);

        let told = stage.pick(OWNER, stage.skiff, ball);

        assert_eq!(stage.held(stage.skiff), Some(32.5));
        assert_eq!(told, [(OWNER, 32.5)]);
        assert!(!stage.present(ball));
    }

    #[test]
    fn a_pick_from_the_operator_refills_the_saurian_it_operates() {
        let mut stage = Stage::new(12.5);
        stage.vehicle_mut(stage.skiff).seats.clear();
        set_operator(&mut stage.harness.world, stage.skiff, operated_by(GUEST));
        stage.harness.sent_kinds();
        let ball = stage.ball(PHLOGISTON_BALL, GUEST);

        let told = stage.pick(GUEST, stage.skiff, ball);

        assert_eq!(stage.held(stage.skiff), Some(32.5));
        assert_eq!(told, [(GUEST, 32.5)]);
        assert!(!stage.present(ball));
    }

    #[test]
    fn a_pick_stops_at_the_vehicle_phlogiston_limit() {
        let mut stage = Stage::new(45.0);
        let ball = stage.ball(PHLOGISTON_BALL, OWNER);

        let told = stage.pick(OWNER, stage.skiff, ball);

        assert_eq!(stage.held(stage.skiff), Some(50.0));
        assert_eq!(told, [(OWNER, 50.0)]);
        assert!(!stage.present(ball));
    }

    #[test]
    fn a_second_pick_of_the_same_ball_is_refused_and_refills_nothing() {
        let mut stage = Stage::new(12.5);
        let ball = stage.ball(PHLOGISTON_BALL, OWNER);

        let first = stage.pick(OWNER, stage.skiff, ball);
        let second = stage.pick(OWNER, stage.skiff, ball);

        assert_eq!(first, [(OWNER, 32.5)]);
        assert!(second.is_empty());
        assert_eq!(stage.held(stage.skiff), Some(32.5));
    }

    #[test]
    fn a_pick_naming_no_phlogiston_ball_of_the_sender_changes_nothing() {
        let mut stage = Stage::new(12.5);
        let particle = stage.ball(PARTICLE, OWNER);
        let food = stage.ball(PHLOGISTON_FOOD, OWNER);
        let theirs = stage.ball(PHLOGISTON_BALL, GUEST);
        let unknown = particle.max(food).max(theirs) + 1;

        for ball in [particle, food, theirs, unknown] {
            assert!(stage.pick(OWNER, stage.skiff, ball).is_empty());
        }

        assert_eq!(stage.held(stage.skiff), Some(12.5));
        assert!(stage.present(particle));
        assert!(stage.present(food));
        assert!(stage.present(theirs));
    }

    #[test]
    fn a_pick_from_a_player_driving_no_phlogiston_saurian_changes_nothing() {
        let mut stage = Stage::new(12.5);
        let ball = stage.ball(PHLOGISTON_BALL, GUEST);

        let on_foot = stage.pick(GUEST, stage.skiff, ball);
        let vacuum = stage.vehicle(ROBOT_VACUUM, GUEST);
        let in_vacuum = stage.pick(GUEST, vacuum, ball);

        assert!(on_foot.is_empty());
        assert!(in_vacuum.is_empty());
        assert_eq!(stage.held(stage.skiff), Some(12.5));
        assert_eq!(stage.held(vacuum), None);
        assert!(stage.present(ball));
    }
}
