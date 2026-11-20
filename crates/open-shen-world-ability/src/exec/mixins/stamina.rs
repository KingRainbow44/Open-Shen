use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_proto::game::ability_invoke_entry::AbilityData;
use open_shen_resources::{ConfigMixin, MixinParams};
use open_shen_world_combat::StaminaRecovery;
use tracing::debug;

use crate::exec::actions::change_avatar_stamina;
use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, eval};

/// Official `AbilityCostStaminaMixin::INTERVAL_TIME`, seconds per client invoke.
const INTERVAL: f32 = 0.3;

/// Official `AbilityCostStaminaMixin::handleMixinInvokeEntry` for an avatar; vehicles are not run.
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
        debug!("{avatar}: stamina cost of a non-avatar, vehicles are not run");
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

#[cfg(test)]
mod tests {
    use open_shen_proto::game::AbilityMixinCostStamina;
    use open_shen_resources::{CostStaminaParams, DynamicFloat, LocalId, MixinKind};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::actions::stamina::testing::{
        alive, drowned, full_stamina, stamina, undecoded,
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
}
