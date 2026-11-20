//! `ServerLuaCall`: the ability half of official `handleAbilityLuaCall`, handed on as an intent.

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, LuaCallType};
use open_shen_types::Uid;
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};

/// A Lua function an ability asks for, run from official `getLuaCallScriptAndCtxVec` on.
#[derive(Clone, Debug, PartialEq)]
pub struct AbilityLuaCall {
    pub call_type: LuaCallType,
    /// The entity the call type's script is looked up from.
    pub src: Entity,
    pub source: Entity,
    pub target: Entity,
    pub function: String,
    /// Zero past `param_num`, which picks how many reach the function.
    pub params: [f32; 3],
    pub param_num: u32,
    /// The groups `SpecificGroup` calls.
    pub call_param_list: Vec<u32>,
    /// The player owning the invoking entity, for the call's GM log.
    pub uid: Option<Uid>,
}

impl Intent for AbilityLuaCall {}

pub(super) fn server_lua_call(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    if let Some(call) = lua_call(world, ctx, action)? {
        request(world, call);
    }
    Ok(())
}

/// The call `action` asks for; none when `paramNum` is past the three official passes.
fn lua_call(
    world: &World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<Option<AbilityLuaCall>, ExecError> {
    let ActionParams::Lua(config) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if config.param_num > 3 {
        debug!(
            "{}: lua call {} takes {} params, past 3",
            ctx.entity, config.func_name, config.param_num
        );
        return Ok(None);
    }

    let mut params = [0.0; 3];
    if config.param_num != 0 {
        let values = [&config.param1, &config.param2, &config.param3];
        params = values.map(|value| eval(world, ctx, &action.type_name, value));
    }
    let src = if config.is_target {
        ctx.target
    } else {
        ctx.entity
    };

    Ok(Some(AbilityLuaCall {
        call_type: config.lua_call_type,
        src,
        source: ctx.entity,
        target: ctx.target,
        function: config.func_name.clone(),
        params,
        param_num: config.param_num,
        call_param_list: config.call_param_list.clone(),
        uid: owner_of(world, ctx.entity).map(|(_, uid)| uid),
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_resources::{DynamicFloat, LuaCallParams, key_hash};

    use super::*;
    use crate::exec::mixins::hook_ctx;
    use crate::exec::testing::{Stage, action};
    use crate::testing::OWNER;

    fn call(params: LuaCallParams) -> ConfigAction {
        let open_shen_resources::Site::Action(action) = action(
            open_shen_resources::ActionKind::ServerLuaCall,
            ActionParams::Lua(Box::new(params)),
        ) else {
            unreachable!()
        };
        action
    }

    fn params(param_num: u32) -> LuaCallParams {
        LuaCallParams {
            func_name: "OnMoonField".to_owned(),
            lua_call_type: LuaCallType::FromGroup,
            call_param_list: vec![7],
            param_num,
            param1: DynamicFloat::Key(key_hash("Radius")),
            param2: DynamicFloat::Const(2.0),
            param3: DynamicFloat::Const(3.0),
            ..LuaCallParams::default()
        }
    }

    /// The avatar's ability aimed at the monster.
    fn ctx(stage: &mut Stage) -> ExecCtx<'static> {
        let (avatar, monster) = (stage.avatar, stage.monster);
        let id = stage.ability(avatar, Vec::new(), &[("Radius", 6.0)]);
        ExecCtx {
            target: monster,
            ..hook_ctx(avatar, avatar, id, None)
        }
    }

    #[test]
    fn server_lua_call_requests_the_lua_call_with_evaluated_params() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(2));

        let call = lua_call(&stage.harness.world, &ctx, &action).unwrap();

        let expected = AbilityLuaCall {
            call_type: LuaCallType::FromGroup,
            src: stage.avatar,
            source: stage.avatar,
            target: stage.monster,
            function: "OnMoonField".to_owned(),
            params: [6.0, 2.0, 3.0],
            param_num: 2,
            call_param_list: vec![7],
            uid: Some(OWNER),
        };
        assert_eq!(call, Some(expected));
    }

    #[test]
    fn server_lua_call_without_a_param_num_passes_zeros() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(0));

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.params, [0.0; 3]);
        assert_eq!(call.param_num, 0);
    }

    #[test]
    fn server_lua_call_under_is_target_calls_on_the_target() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(LuaCallParams {
            is_target: true,
            ..params(1)
        });

        let call = lua_call(&stage.harness.world, &ctx, &action)
            .unwrap()
            .unwrap();

        assert_eq!(call.src, stage.monster);
        assert_eq!(call.source, stage.avatar);
    }

    #[test]
    fn server_lua_call_with_more_than_three_params_requests_nothing() {
        let mut stage = Stage::new(&[]);
        let ctx = ctx(&mut stage);
        let action = call(params(4));

        let call = lua_call(&stage.harness.world, &ctx, &action).unwrap();

        assert_eq!(call, None);
    }
}
