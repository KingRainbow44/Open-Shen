//! 7.2's `ChangePhlogistonMixin`: each client tick moves its player's or its vehicle's phlogiston.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ConfigMixin, FrigidCostType, MixinParams, PhlogistonTarget};

use crate::exec::mixins::{MixinSlot, meter_owner};
use crate::exec::predicates::GadgetEntityType;
use crate::exec::{ExecCtx, ExecError, eval};

/// One tick's change of the player's phlogiston.
///
/// The game seam applies it to `CurPhlogiston`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhlogistonChanged {
    pub player: Entity,
    pub change: PhlogistonChange,
}

impl Event for PhlogistonChanged {}

/// One change of a vehicle's own phlogiston, for the tick's holder.
///
/// World-gadget applies it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VehiclePhlogistonChanged {
    pub vehicle: Entity,
    pub change: PhlogistonChange,
    pub overflow: PhlogistonOverflow,
}

impl Event for VehiclePhlogistonChanged {}

/// Where the part of a change goes that the vehicle cannot pay or hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhlogistonOverflow {
    Dropped,
    ToDriver,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PhlogistonChange {
    By(f32),
    To(f32),
}

/// The 7.2 client's tick sends argument 135 with no payload, so the amount comes from the config.
pub(super) fn change_phlogiston(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ChangePhlogiston(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };

    let speed = eval(world, ctx, &mixin.type_name, &params.speed);
    let change = match params.cost_type {
        FrigidCostType::Cost => PhlogistonChange::By(-params.interval * speed),
        FrigidCostType::Add => PhlogistonChange::By(params.interval * speed),
        FrigidCostType::Set => PhlogistonChange::To(speed),
    };

    route(world, ctx, params.target_type, change);

    Ok(())
}

/// `Vehicle` sites sit on the saurian's own abilities, so the holder is the vehicle.
///
/// An `Auto` site on a vehicle moves the vehicle first, then its driver.
pub(crate) fn route(
    world: &mut World,
    ctx: &ExecCtx,
    target: PhlogistonTarget,
    change: PhlogistonChange,
) {
    let vehicle = ctx.entity;
    let overflow = match target {
        PhlogistonTarget::Vehicle => Some(PhlogistonOverflow::Dropped),
        PhlogistonTarget::Auto if is_vehicle(world, vehicle) => Some(PhlogistonOverflow::ToDriver),
        _ => None,
    };
    if let Some(overflow) = overflow {
        emit(
            world,
            VehiclePhlogistonChanged { vehicle, change, overflow },
        );
        return;
    }

    if let Some(player) = meter_owner(world, ctx) {
        emit(world, PhlogistonChanged { player, change });
    }
}

fn is_vehicle(world: &World, entity: Entity) -> bool {
    world
        .get::<GadgetEntityType>(entity)
        .is_some_and(|kind| kind.0 == "Vehicle")
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_proto::game::{
        AbilityInvokeEntryHead, AbilityScalarValueEntry, AbilityString, ability_scalar_value_entry,
        ability_string,
    };
    use open_shen_resources::{
        ChangePhlogistonParams, DynamicFloat, FrigidCostType, LocalId, MixinKind, Op,
        PhlogistonTarget, Site, Token, key_hash,
    };
    use open_shen_types::FightProp;
    use open_shen_world_scene::info::ServerEntity;

    use super::*;
    use crate::exec::testing::{Stage, mixin};
    use crate::grant::team::init_server_entity_abilities;
    use crate::testing::OWNER;

    const SITE: LocalId = LocalId::AbilityMixin { mixin: 0, config: 0, action: 0 };

    fn change(cost_type: FrigidCostType, target_type: PhlogistonTarget) -> Site {
        let params = ChangePhlogistonParams {
            speed: DynamicFloat::Const(4.0),
            cost_type,
            interval: 0.5,
            target_type,
        };
        mixin(
            MixinKind::ChangePhlogiston,
            MixinParams::ChangePhlogiston(params),
        )
    }

    fn changed(stage: &mut Stage, holder: Entity, site: Site) -> Vec<PhlogistonChanged> {
        let id = stage.ability(holder, vec![(SITE, site)], &[]);
        stage.invoke(holder, id, SITE, None, AbilityData::default());

        stage.harness.events::<PhlogistonChanged>()
    }

    #[test]
    fn a_cost_tick_on_an_avatar_spends_its_players_interval_times_speed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let site = change(FrigidCostType::Cost, PhlogistonTarget::Team);

        let changed = changed(&mut stage, avatar, site);

        let player = stage.harness.player(OWNER);
        let spent = PhlogistonChanged { player, change: PhlogistonChange::By(-2.0) };
        assert_eq!(changed, [spent]);
    }

    #[test]
    fn an_add_tick_on_the_team_entity_adds_and_a_set_tick_sets_the_speed() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let scene = stage.harness.big_world();
        let team = stage.harness.team_entity(OWNER, scene);
        init_server_entity_abilities(&mut stage.harness.world, team, ServerEntity::Team);

        changed(
            &mut stage,
            team,
            change(FrigidCostType::Add, PhlogistonTarget::Auto),
        );
        let changed = changed(
            &mut stage,
            team,
            change(FrigidCostType::Set, PhlogistonTarget::Own),
        );

        let changes: Vec<PhlogistonChange> = changed.iter().map(|tick| tick.change).collect();
        assert_eq!(
            changes,
            [PhlogistonChange::By(2.0), PhlogistonChange::To(4.0)]
        );
    }

    #[test]
    fn a_tick_reads_the_global_value_the_client_set_on_the_caster() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let freeze = AbilityScalarValueEntry {
            key: Some(AbilityString {
                r#type: Some(ability_string::Type::Str("NyxFreeze".to_owned())),
                ..AbilityString::default()
            }),
            value: Some(ability_scalar_value_entry::Value::FloatValue(1.0)),
            ..AbilityScalarValueEntry::default()
        };

        let speed = [
            Token::Num(12.0),
            Token::Key(key_hash("NyxFreeze")),
            Token::Op(Op::Mul),
        ];
        let params = ChangePhlogistonParams {
            speed: DynamicFloat::Expr(Box::new(speed)),
            cost_type: FrigidCostType::Cost,
            interval: 0.5,
            target_type: PhlogistonTarget::Team,
        };

        let site = mixin(
            MixinKind::ChangePhlogiston,
            MixinParams::ChangePhlogiston(params),
        );

        let head = AbilityInvokeEntryHead::default();
        let payload = AbilityData::AbilityMetaGlobalFloatValue(freeze);
        stage.invoke_head(avatar, head, payload);
        let changed = changed(&mut stage, avatar, site);

        let changes: Vec<PhlogistonChange> = changed.iter().map(|tick| tick.change).collect();
        assert_eq!(changes, [PhlogistonChange::By(-6.0)]);
    }

    #[test]
    fn a_vehicle_target_tick_moves_its_holders_phlogiston_not_a_players() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let vehicle = stage.monster;
        let site = change(FrigidCostType::Cost, PhlogistonTarget::Vehicle);

        let players = changed(&mut stage, vehicle, site);

        let spent = VehiclePhlogistonChanged {
            vehicle,
            change: PhlogistonChange::By(-2.0),
            overflow: PhlogistonOverflow::Dropped,
        };
        assert_eq!(players, []);
        assert_eq!(stage.harness.events::<VehiclePhlogistonChanged>(), [spent]);
    }

    #[test]
    fn an_auto_tick_on_a_vehicle_moves_the_vehicle_before_its_driver() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let vehicle = stage.monster;
        let kind = GadgetEntityType("Vehicle".to_owned());
        stage.harness.world.entity_mut(vehicle).insert(kind);
        let site = change(FrigidCostType::Cost, PhlogistonTarget::Auto);

        let players = changed(&mut stage, vehicle, site);

        let spent = VehiclePhlogistonChanged {
            vehicle,
            change: PhlogistonChange::By(-2.0),
            overflow: PhlogistonOverflow::ToDriver,
        };
        assert_eq!(players, []);
        assert_eq!(stage.harness.events::<VehiclePhlogistonChanged>(), [spent]);
    }
}
