use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, key_hash};

use crate::exec::{ExecCtx, ExecError, eval};
use crate::instance::Abilities;

/// Official `setServerFloatParam`: the server's own map, read only under the switch.
pub(super) fn set_override_map_value(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::SetOverrideMapValue(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let kind = &action.type_name;
    let mut value = eval(world, ctx, kind, &params.value);
    if params.use_limit_range {
        let min = eval(world, ctx, kind, &params.min_value);
        let max = eval(world, ctx, kind, &params.max_value);
        value = value.max(min).min(max);
    }

    let instance = world
        .get_mut::<Abilities>(ctx.caster)
        .and_then(|abilities| abilities.into_inner().get_mut(ctx.ability));
    if let Some(instance) = instance {
        instance
            .server_overrides
            .set(key_hash(&params.override_map_key), value);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, DynamicFloat, SetOverrideMapValueParams};
    use open_shen_types::FightProp;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};

    #[test]
    fn a_limited_value_is_clamped_into_the_server_map_only() {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let params = SetOverrideMapValueParams {
            override_map_key: "Stack".to_owned(),
            value: DynamicFloat::Const(12.0),
            use_limit_range: true,
            min_value: DynamicFloat::Const(0.0),
            max_value: DynamicFloat::Const(5.0),
        };
        let site = action(
            ActionKind::SetOverrideMapValue,
            ActionParams::SetOverrideMapValue(Box::new(params)),
        );
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);

        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let abilities = stage.harness.world.get::<Abilities>(avatar).unwrap();
        let instance = abilities.get(id).unwrap();
        assert_eq!(instance.server_overrides.get(key_hash("Stack")), Some(5.0));
        assert_eq!(instance.overrides.get(key_hash("Stack")), None);
    }
}
