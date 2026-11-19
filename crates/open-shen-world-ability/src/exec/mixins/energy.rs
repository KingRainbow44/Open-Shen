use open_shen_ecs::prelude::*;
use open_shen_proto::game::PropChangeReason;
use open_shen_resources::{ConfigMixin, MixinParams};
use open_shen_world_combat::{EnergyGain, add_energy};

use crate::exec::mixins::MixinSlot;
use crate::exec::{ExecCtx, ExecError, eval};

/// Official `AbilityReviveElemEnergyMixin::handleMixinInvokeEntry`; the client keeps the period.
pub(super) fn revive_elem_energy(
    world: &mut World,
    ctx: &ExecCtx,
    mixin: &ConfigMixin,
    _: MixinSlot,
) -> Result<(), ExecError> {
    let MixinParams::ReviveElemEnergy(params) = &mixin.params else {
        return Err(ExecError::Invalid(mixin.type_name.clone()));
    };
    let base = eval(world, ctx, &mixin.type_name, &params.base_energy);
    let ratio = eval(world, ctx, &mixin.type_name, &params.ratio);

    add_energy(
        world,
        ctx.entity,
        EnergyGain::Flat(base * ratio),
        PropChangeReason::ABILITY,
        &[],
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{DynamicFloat, LocalId, MixinKind, ReviveElemEnergyParams, key_hash};
    use open_shen_types::FightProp;
    use open_shen_world_combat::FightProps;

    use super::*;
    use crate::exec::testing::{Stage, mixin};

    #[test]
    fn each_invoke_revives_base_energy_times_ratio() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0), (FightProp::MaxFireEnergy, 60.0)]);
        let avatar = stage.avatar;
        let params = ReviveElemEnergyParams {
            base_energy: DynamicFloat::Const(1.0),
            ratio: DynamicFloat::Key(key_hash("Ratio")),
        };
        let site = LocalId::ModifierMixin {
            modifier: 0,
            mixin: 0,
            config: 0,
            action: 0,
        };
        let revive = mixin(
            MixinKind::ReviveElemEnergy,
            MixinParams::ReviveElemEnergy(params),
        );
        let id = stage.ability_with(avatar, vec![(site, revive)], &[("Ratio", 4.0)], 1);
        stage.apply(avatar, id, 0, 3);
        let head = open_shen_proto::game::AbilityInvokeEntryHead {
            instanced_ability_id: id.0,
            instanced_modifier_id: 3,
            local_id: site.encode(),
            ..Default::default()
        };

        stage.invoke_head(avatar, head.clone(), AbilityData::default());
        stage.invoke_head(avatar, head, AbilityData::default());

        let props = stage.harness.world.get::<FightProps>(avatar).unwrap();
        assert_eq!(props.energy().unwrap().1, 8.0);
    }
}
