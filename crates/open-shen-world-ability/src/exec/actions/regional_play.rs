use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, RegionalPlayVarType};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, note_unimplemented};

type VarFn = fn(&mut World, Entity, RegionalPlayVarType, f32);

/// feature-exploration's var calls on a player; the seam inserts them when that feature runs.
#[derive(Resource, Clone, Copy, Debug)]
pub struct RegionalPlayVarHooks {
    /// Official `setVarValue`.
    pub set: VarFn,
    /// Official `addVarValue`, or `subVarValue` for a negative amount.
    pub add: VarFn,
}

pub(super) fn set_regional_play_var(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    change_var(world, ctx, action, |hooks| hooks.set)
}

pub(super) fn add_regional_play_var(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    change_var(world, ctx, action, |hooks| hooks.add)
}

/// Official `setRegionalPlayVarValueHandler` and `addRegionalPlayVarValueHandler`.
fn change_var(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
    pick: fn(&RegionalPlayVarHooks) -> VarFn,
) -> Result<(), ExecError> {
    let ActionParams::RegionalPlayVar(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some(hooks) = world.get_resource::<RegionalPlayVarHooks>().copied() else {
        note_unimplemented(world, &action.type_name);
        return Ok(());
    };
    let Some((player, _)) = owner_of(world, ctx.target) else {
        debug!("{}: {} reaches no player", ctx.target, action.type_name);
        return Ok(());
    };
    let Some(var) = RegionalPlayVarType::from_name(&params.var_type) else {
        debug!("regional play var {} has no known type", params.var_type);
        return Ok(());
    };

    pick(&hooks)(world, player, var, params.var_value);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, RegionalPlayVarParams, Site};

    use super::*;
    use crate::exec::UnimplementedStats;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const ENERGY: RegionalPlayVarType = RegionalPlayVarType::LightStoneEnergy;
    const ENERGY_NAME: &str = "LightStoneEnergy";
    const MOON_FATIGUE: RegionalPlayVarType = RegionalPlayVarType::MoonFatigueValue;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Call {
        Set,
        Add,
    }

    #[derive(Resource, Default)]
    struct Calls(Vec<CallRecord>);

    type CallRecord = (Call, Entity, RegionalPlayVarType, f32);

    const RECORDING: RegionalPlayVarHooks = RegionalPlayVarHooks {
        set: |world, player, var, value| record(world, (Call::Set, player, var, value)),
        add: |world, player, var, value| record(world, (Call::Add, player, var, value)),
    };

    fn record(world: &mut World, call: CallRecord) {
        world.resource_mut::<Calls>().0.push(call);
    }

    fn site(kind: ActionKind, var_type: &str, var_value: f32) -> Site {
        let params = RegionalPlayVarParams {
            var_type: var_type.to_owned(),
            var_value,
        };
        action(kind, ActionParams::RegionalPlayVar(params))
    }

    /// `OWNER`'s avatar invokes `site` on itself, under `hooks`.
    fn run(site: Site, hooks: Option<RegionalPlayVarHooks>) -> (Stage, Vec<CallRecord>) {
        let mut stage = Stage::new(&[]);
        let world = &mut stage.harness.world;
        world.init_resource::<Calls>();
        if let Some(hooks) = hooks {
            world.insert_resource(hooks);
        }

        let avatar = stage.avatar;
        let id = stage.ability(avatar, vec![(on_added(1), site)], &[]);
        stage.invoke(avatar, id, on_added(1), None, AbilityData::default());

        let calls = stage.harness.world.resource::<Calls>().0.clone();

        (stage, calls)
    }

    #[test]
    fn add_regional_play_var_value_adds_to_the_target_players_var() {
        let site = site(ActionKind::AddRegionalPlayVarValue, ENERGY_NAME, -1.0);
        let (mut stage, calls) = run(site, Some(RECORDING));
        let player = stage.harness.player(OWNER);
        assert_eq!(calls, [(Call::Add, player, ENERGY, -1.0)]);
    }

    #[test]
    fn set_regional_play_var_value_sets_the_target_players_var() {
        let site = site(ActionKind::SetRegionalPlayVarValue, ENERGY_NAME, 2.0);
        let (mut stage, calls) = run(site, Some(RECORDING));
        let player = stage.harness.player(OWNER);
        assert_eq!(calls, [(Call::Set, player, ENERGY, 2.0)]);
    }

    #[test]
    fn a_var_type_newer_than_3_4_reaches_the_hooks() {
        let kind = ActionKind::AddRegionalPlayVarValue;
        let (mut stage, calls) = run(site(kind, "MoonFatigueValue", 60.0), Some(RECORDING));
        let player = stage.harness.player(OWNER);
        assert_eq!(calls, [(Call::Add, player, MOON_FATIGUE, 60.0)]);
    }

    #[test]
    fn an_unknown_var_type_changes_nothing() {
        let kind = ActionKind::AddRegionalPlayVarValue;
        let (_, calls) = run(site(kind, "Unknown", 60.0), Some(RECORDING));
        assert!(calls.is_empty());
    }

    #[test]
    fn without_the_hooks_a_var_action_is_only_relayed() {
        let site = site(ActionKind::AddRegionalPlayVarValue, ENERGY_NAME, 1.0);

        let (stage, calls) = run(site, None);

        assert!(calls.is_empty());
        let stats = &stage.harness.world.resource::<UnimplementedStats>().0;
        let kind = ActionKind::AddRegionalPlayVarValue.type_name();
        assert!(stats.keys().any(|name| &*name.0 == kind));
    }
}
