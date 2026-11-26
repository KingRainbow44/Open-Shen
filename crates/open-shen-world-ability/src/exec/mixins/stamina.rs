use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, ConfigTypeName, CostStaminaParams, MixinParams};
use open_shen_world_combat::{StaminaHooks, StaminaRecovery};
use tracing::debug;

use crate::exec::actions::change_avatar_stamina;
use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, eval};

/// Official `AbilityCostStaminaMixin::INTERVAL_TIME`, seconds per client invoke.
const INTERVAL: f32 = 0.3;

/// Official `AbilityCostStaminaMixin::handleMixinInvokeEntry`, on an avatar's player or a vehicle.
pub(super) fn cost_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::CostStamina(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let avatar = ctx.entity;
    if world.get::<Avatar>(avatar).is_none() {
        cost_vehicle_stamina(world, ctx, &mixin.type_name, params);
        return Ok(());
    }
    let Some((player, _)) = owner_of(world, avatar) else {
        return Ok(());
    };
    let max = world
        .get::<StaminaRecovery>(player)
        .map_or(0.0, |recovery| recovery.limit.0 as f32 / 100.0);
    let kind = &mixin.type_name;
    let ratio = eval(world, ctx, kind, &params.cost_stamina_ratio);
    let delta = eval(world, ctx, kind, &params.cost_stamina_delta);
    let is_swim = match ctx.payload {
        AbilityData::AbilityMixinCostStamina(payload) => payload.is_swim,
        AbilityData::Raw { bytes, .. } if !bytes.is_empty() => {
            debug!("{avatar}: stamina cost payload did not decode");
            return Ok(());
        }
        _ => false,
    };

    change_avatar_stamina(world, avatar, -((ratio * max + delta) * INTERVAL), is_swim);
    Ok(())
}

/// The vehicle branch: the same cost against the vehicle's own limit, with no drowning.
fn cost_vehicle_stamina(
    world: &mut World,
    ctx: &ExecCtx,
    kind: &ConfigTypeName,
    params: &CostStaminaParams,
) {
    let vehicle = ctx.entity;
    let Some(vehicles) = world.resource::<StaminaHooks>().vehicles else {
        return;
    };
    let Some(max) = (vehicles.max)(world, vehicle) else {
        debug!("{vehicle}: stamina cost of neither an avatar nor a vehicle");
        return;
    };
    let ratio = eval(world, ctx, kind, &params.cost_stamina_ratio);
    let delta = eval(world, ctx, kind, &params.cost_stamina_delta);

    (vehicles.change)(world, vehicle, -((max * ratio + delta) * INTERVAL));
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityMixinCostStamina;
    use open_shen_resources::{DynamicFloat, LocalId, MixinKind};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::actions::stamina::testing::{
        alive, drowned, full_stamina, stamina, undecoded, vehicle_stamina, with_vehicle,
    };
    use crate::exec::testing::{Stage, mixin};

    const SITE: LocalId = LocalId::AbilityMixin {
        mixin: 0,
        config: 0,
        action: 0,
    };

    fn cost(ratio: f32, delta: f32) -> open_shen_resources::Site {
        let params = CostStaminaParams {
            cost_stamina_delta: DynamicFloat::Const(delta),
            cost_stamina_ratio: DynamicFloat::Const(ratio),
        };
        mixin(MixinKind::CostStamina, MixinParams::CostStamina(params))
    }

    #[test]
    fn each_invoke_costs_the_ratio_of_max_stamina_plus_the_delta_per_interval() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, cost(0.1, 2.0))], &[]);

        stage.invoke(avatar, id, SITE, None, AbilityData::default());

        // (0.1 * 240 + 2) points * 0.3 s.
        assert_eq!(stamina(&mut stage), 24_000 - 780);
    }

    #[test]
    fn a_swim_cost_that_empties_stamina_drowns_the_team() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        alive(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, cost(4.0, 0.0))], &[]);
        let swim = AbilityData::AbilityMixinCostStamina(AbilityMixinCostStamina {
            is_swim: true,
            ..AbilityMixinCostStamina::default()
        });

        stage.invoke(avatar, id, SITE, None, swim);

        assert_eq!(stamina(&mut stage), 0);
        assert!(drowned(&stage));
    }

    #[test]
    fn a_land_cost_that_empties_stamina_drowns_nobody() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        alive(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, cost(4.0, 0.0))], &[]);

        stage.invoke(avatar, id, SITE, None, AbilityData::default());

        assert_eq!(stamina(&mut stage), 0);
        assert!(!drowned(&stage));
    }

    #[test]
    fn a_cost_whose_payload_did_not_decode_is_refused() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(SITE, cost(0.1, 2.0))], &[]);

        stage.invoke(avatar, id, SITE, None, undecoded());

        assert_eq!(stamina(&mut stage), 24_000);
    }

    #[test]
    fn a_vehicle_pays_the_ratio_of_its_own_limit_plus_the_delta_per_interval() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        full_stamina(&mut stage);
        let vehicle = with_vehicle(&mut stage, 200.0);
        let id = stage.ability(vehicle, vec![(SITE, cost(0.1, 2.0))], &[]);

        stage.invoke(vehicle, id, SITE, None, AbilityData::default());

        // (0.1 * 200 + 2) points * 0.3 s, and the player's own stamina untouched.
        assert!((vehicle_stamina(&stage, vehicle) - (200.0 - 6.6)).abs() < 1e-3);
        assert_eq!(stamina(&mut stage), 24_000);
    }
}
