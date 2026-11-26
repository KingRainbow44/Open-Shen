use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_world_combat::{self as combat, StaminaHooks, StaminaReason, change_stamina};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};

/// Official `reviveStaminaHandler`: a positive value, on an avatar's player or a vehicle.
pub(super) fn revive_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let Some(points) = positive_value(world, ctx, action)? else {
        return Ok(());
    };
    if let Some((player, delta)) = player_delta(world, ctx.target, points) {
        change_stamina(world, player, delta, StaminaReason::Ability);
    } else {
        revive_vehicle_stamina(world, ctx.target, points);
    }

    Ok(())
}

/// The vehicle branch; a target that is neither an avatar nor a vehicle is only logged.
fn revive_vehicle_stamina(world: &mut World, target: Entity, points: f32) {
    let vehicles = world.resource::<StaminaHooks>().vehicles;
    let Some(vehicles) = vehicles.filter(|hooks| (hooks.max)(world, target).is_some()) else {
        debug!("{target}: stamina revive of neither an avatar nor a vehicle");
        return;
    };
    (vehicles.change)(world, target, points);
}

/// Official `deductStaminaHandler`: the client's `is_swim` forces a drowning at zero.
pub(super) fn deduct_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let Some(points) = positive_value(world, ctx, action)? else {
        return Ok(());
    };
    let is_swim = match ctx.payload {
        AbilityData::AbilityActionDeductStamina(payload) => payload.is_swim,
        AbilityData::Raw { bytes, .. } if !bytes.is_empty() => {
            debug!("{}: stamina deduction payload did not decode", ctx.entity);
            return Ok(());
        }
        _ => false,
    };

    change_avatar_stamina(world, ctx.target, -points, is_swim);

    Ok(())
}

/// Official refuses a value of 0 or below with a log, not a fail notify.
fn positive_value(
    world: &World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<Option<f32>, ExecError> {
    let ActionParams::Value(value) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let value = eval(world, ctx, &action.type_name, value);
    Ok((value > 0.0).then_some(value))
}

/// Official `Avatar::changeStamina` by points; a non-avatar target is skipped.
pub(crate) fn change_avatar_stamina(
    world: &mut World,
    avatar: Entity,
    points: f32,
    force_zero_die: bool,
) {
    let Some((player, delta)) = player_delta(world, avatar, points) else {
        return;
    };
    let reason = StaminaReason::Ability;
    combat::change_avatar_stamina(world, player, avatar, delta, reason, force_zero_die);
}

/// Points to the hundredths the stamina calls take, with the player of an avatar target.
fn player_delta(world: &World, avatar: Entity, points: f32) -> Option<(Entity, i32)> {
    world.get::<Avatar>(avatar)?;
    let (player, _) = owner_of(world, avatar)?;
    Some((player, (points * 100.0).round() as i32))
}

#[cfg(test)]
pub(crate) mod testing {
    use open_shen_ecs::prelude::*;
    use open_shen_ecs::seam::{Stamina, StaminaValue};
    use open_shen_proto::game::AbilityInvokeArgument;
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_types::{LifeState, PlayerDieType};
    use open_shen_world_combat::{Life, StaminaHooks, VehicleStaminaHooks, set_limit};

    use crate::exec::testing::Stage;
    use crate::testing::OWNER;

    pub(crate) fn full_stamina(stage: &mut Stage) {
        let player = stage.harness.player(OWNER);
        let world = &mut stage.harness.world;
        set_limit(world, player, StaminaValue(24_000));
        world.entity_mut(player).insert(Stamina {
            cur_persist: StaminaValue(24_000),
            cur_temporary: StaminaValue(0),
        });
    }

    /// A living avatar, so a drowning shows on its `Life`.
    pub(crate) fn alive(stage: &mut Stage) {
        stage
            .harness
            .world
            .entity_mut(stage.avatar)
            .insert(Life::ALIVE);
    }

    pub(crate) fn drowned(stage: &Stage) -> bool {
        let life = stage.harness.world.get::<Life>(stage.avatar).unwrap();
        life.state == LifeState::Dead && life.die_type == PlayerDieType::Drawn
    }

    /// A payload that failed to decode as its message.
    pub(crate) fn undecoded() -> AbilityData {
        AbilityData::Raw {
            argument: AbilityInvokeArgument(0),
            origin: 0,
            bytes: vec![0xff],
        }
    }

    /// Runtime only: a test vehicle's stamina, read and moved through world-combat's hooks.
    #[derive(Component)]
    pub(crate) struct TestVehicle {
        cur: f32,
        max: f32,
    }

    /// The stage's monster as a vehicle with full stamina, and the hooks that reach it.
    pub(crate) fn with_vehicle(stage: &mut Stage, max: f32) -> Entity {
        let hooks = VehicleStaminaHooks {
            tick: |_, _, _| {},
            max: |world, entity| world.get::<TestVehicle>(entity).map(|vehicle| vehicle.max),
            change: |world, entity, points| {
                if let Some(mut vehicle) = world.get_mut::<TestVehicle>(entity) {
                    vehicle.cur = (vehicle.cur + points).clamp(0.0, vehicle.max);
                }
            },
        };
        let world = &mut stage.harness.world;
        world.resource_mut::<StaminaHooks>().vehicles = Some(hooks);
        let vehicle = stage.monster;
        world
            .entity_mut(vehicle)
            .insert(TestVehicle { cur: max, max });
        vehicle
    }

    pub(crate) fn set_vehicle_stamina(stage: &mut Stage, vehicle: Entity, cur: f32) {
        let world = &mut stage.harness.world;
        world.get_mut::<TestVehicle>(vehicle).unwrap().cur = cur;
    }

    pub(crate) fn vehicle_stamina(stage: &Stage, vehicle: Entity) -> f32 {
        stage.harness.world.get::<TestVehicle>(vehicle).unwrap().cur
    }

    pub(crate) fn stamina(stage: &mut Stage) -> u32 {
        let player = stage.harness.player(OWNER);
        stage
            .harness
            .world
            .get::<Stamina>(player)
            .unwrap()
            .cur_persist
            .0
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityActionDeductStamina;
    use open_shen_resources::{ActionKind, DynamicFloat};
    use open_shen_types::FightProp;

    use super::testing::*;
    use super::*;
    use crate::exec::testing::{Stage, action, on_added};

    #[test]
    fn deduct_and_revive_move_the_players_stamina_in_points() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let value = |points| ActionParams::Value(DynamicFloat::Const(points));
        let sites = vec![
            (on_added(1), action(ActionKind::DeductStamina, value(75.0))),
            (on_added(2), action(ActionKind::ReviveStamina, value(20.0))),
            (on_added(3), action(ActionKind::DeductStamina, value(-5.0))),
        ];
        let id = stage.ability(avatar, sites, &[]);
        let swim = AbilityData::AbilityActionDeductStamina(AbilityActionDeductStamina {
            is_swim: true,
            ..AbilityActionDeductStamina::default()
        });

        stage.invoke(avatar, id, on_added(1), None, swim);
        assert_eq!(stamina(&mut stage), 24_000 - 7_500);
        stage.invoke(avatar, id, on_added(2), None, AbilityData::default());
        stage.invoke(avatar, id, on_added(3), None, AbilityData::default());
        assert_eq!(stamina(&mut stage), 24_000 - 5_500);
    }

    #[test]
    fn revive_fills_a_vehicles_own_stamina() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let vehicle = with_vehicle(&mut stage, 200.0);
        set_vehicle_stamina(&mut stage, vehicle, 150.0);
        let site = action(
            ActionKind::ReviveStamina,
            ActionParams::Value(DynamicFloat::Const(20.0)),
        );
        let id = stage.ability(vehicle, vec![(on_added(1), site)], &[]);

        stage.invoke(vehicle, id, on_added(1), None, AbilityData::default());

        assert_eq!(vehicle_stamina(&stage, vehicle), 170.0);
        assert_eq!(stamina(&mut stage), 24_000);
    }

    #[test]
    fn a_swim_deduction_that_empties_stamina_drowns_the_team() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        alive(&mut stage);
        let avatar = stage.avatar;
        let site = action(
            ActionKind::DeductStamina,
            ActionParams::Value(DynamicFloat::Const(240.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);
        let swim = AbilityData::AbilityActionDeductStamina(AbilityActionDeductStamina {
            is_swim: true,
            ..AbilityActionDeductStamina::default()
        });

        stage.invoke(avatar, id, on_added(1), None, swim);

        assert_eq!(stamina(&mut stage), 0);
        assert!(drowned(&stage));
    }

    #[test]
    fn a_land_deduction_that_empties_stamina_drowns_nobody() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        alive(&mut stage);
        let avatar = stage.avatar;
        let site = action(
            ActionKind::DeductStamina,
            ActionParams::Value(DynamicFloat::Const(240.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        assert_eq!(stamina(&mut stage), 0);
        assert!(!drowned(&stage));
    }

    #[test]
    fn a_deduction_whose_payload_did_not_decode_is_refused() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let site = action(
            ActionKind::DeductStamina,
            ActionParams::Value(DynamicFloat::Const(10.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, undecoded());

        assert_eq!(stamina(&mut stage), 24_000);
    }

    #[test]
    fn stamina_actions_on_a_monster_do_nothing() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let (avatar, monster) = (stage.avatar, stage.monster);
        let site = action(
            ActionKind::DeductStamina,
            ActionParams::Value(DynamicFloat::Const(10.0)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(
            avatar,
            id,
            on_added(1),
            Some(monster),
            AbilityData::default(),
        );

        assert_eq!(stamina(&mut stage), 24_000);
    }
}
