//! Nod-Krai's actions: the magnet skill's charge and push, a dropped object, a moon plant's level.

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_resources::{ActionParams, ConfigAction, FrigidCostType, ResourcePack, key_hash};
use open_shen_world_scene::info::ServerEntity;
use open_shen_world_scene::team::entities::TeamEntity;

use crate::exec::mixins::{hold_by_team, meter_owner, stop_carrying};
use crate::exec::{ExecCtx, ExecError, eval};
use crate::grant::group::teams_of;
use crate::values::{ServerGlobalValues, seed_server_global_values, set_server_global_value};

const POWER_LIMIT: &str = "CONST_VALUE_MAGNET_POWER_LIMIT";
/// Names the team entity's value the client's charge display reads.
const POWER_KEY: &str = "CONST_VALUE_MAGNET_POWER_TEAM_SGV_KEY";
const LUNARIS_LEVEL: &str = "SGV_CODE_Lunaris_Level";

struct PowerConsts {
    key: String,
    limit: f32,
}

fn power_consts(data: &ResourcePack) -> Option<PowerConsts> {
    let rows = &data.item().const_values;
    let limit = rows.get(POWER_LIMIT)?.first()?.parse().ok()?;
    let key = rows.get(POWER_KEY)?.first()?.clone();

    Some(PowerConsts { key, limit })
}

pub(super) fn change_magnet_power(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::MagnetPower(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let value = eval(world, ctx, &action.type_name, &params.value);
    if let Some(player) = meter_owner(world, ctx) {
        change_power(world, player, params.cost_type, value);
    }

    Ok(())
}

/// Charges a player's magnet skill, up to its limit.
pub fn add_magnet_power(world: &mut World, player: Entity, amount: f32) {
    change_power(world, player, FrigidCostType::Add, amount);
}

fn change_power(world: &mut World, player: Entity, change: FrigidCostType, value: f32) {
    let data = world.resource::<GameData>().0.clone();
    let Some(PowerConsts { key, limit }) = power_consts(&data) else {
        return;
    };

    for team in teams_of(world, player) {
        let held = world
            .get::<ServerGlobalValues>(team)
            .and_then(|values| values.get(key_hash(&key)))
            .unwrap_or(0.0);
        let power = match change {
            FrigidCostType::Add => held + value,
            FrigidCostType::Cost => held - value,
            FrigidCostType::Set => value,
        };
        set_server_global_value(world, team, &key, power.clamp(0.0, limit));
    }
}

/// Spawned hook: a team entity appears with its charge at 0, so the client has a value to watch.
pub(crate) fn seed_team_power(world: &mut World, team: Entity, kind: ServerEntity) {
    if kind != ServerEntity::Team {
        return;
    }

    let data = world.resource::<GameData>().0.clone();
    if let Some(consts) = power_consts(&data) {
        seed_server_global_values(world, team, &BTreeMap::from([(consts.key, 0.0)]));
    }
}

/// The magnet skill's push or pull, by the team on the magnet it aims at.
pub(super) fn trigger_single_magnet(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigAction,
) -> Result<(), ExecError> {
    let team = ctx.entity;
    if world.get::<TeamEntity>(team).is_some() && ctx.target != team {
        hold_by_team(world, team, ctx.target);
    }

    Ok(())
}

/// `ForceCancelAbsorbThrow`, its gadget form on the object and its team form on the team.
pub(super) fn force_cancel_carry(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::Carry(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    stop_carrying(world, ctx.target, &params.tag);

    Ok(())
}

pub(super) fn set_lunaris_level(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::LunarisLevel(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let level = eval(world, ctx, &action.type_name, &params.level);
    set_server_global_value(world, ctx.target, LUNARIS_LEVEL, level);

    Ok(())
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::ability_invoke_entry::AbilityData;
    use open_shen_resources::{ActionKind, DynamicFloat, LunarisLevelParams, MagnetPowerParams};
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::exec::testing::{Stage, action, on_added};
    use crate::testing::OWNER;

    const KEY: &str = "SGV_PlayerTeam_MagnetPower";

    fn stage_with_team() -> (Stage, Entity) {
        let mut stage = Stage::new(&[]);
        let world = &stage.harness.world;
        let scene = world.get::<InScene>(stage.avatar).unwrap().scene;
        let team = stage.harness.team_entity(OWNER, scene);

        (stage, team)
    }

    fn shown(stage: &Stage, entity: Entity, key: &str) -> Option<f32> {
        let values = stage.harness.world.get::<ServerGlobalValues>(entity)?;

        values.get(key_hash(key))
    }

    #[test]
    fn the_magnet_charge_fills_to_its_limit_and_a_throw_empties_it() {
        let (mut stage, team) = stage_with_team();
        let player = stage.harness.player(OWNER);

        add_magnet_power(&mut stage.harness.world, player, 60.0);
        assert_eq!(shown(&stage, team, KEY), Some(60.0));
        add_magnet_power(&mut stage.harness.world, player, 60.0);
        assert_eq!(shown(&stage, team, KEY), Some(100.0));

        let params = MagnetPowerParams {
            value: DynamicFloat::Const(0.0),
            cost_type: FrigidCostType::Set,
        };
        let site = action(
            ActionKind::ChangeMagnetPower,
            ActionParams::MagnetPower(params),
        );
        let id = stage.ability(team, vec![(on_added(1), site)], &[]);
        stage.invoke(team, id, on_added(1), None, AbilityData::default());
        assert_eq!(shown(&stage, team, KEY), Some(0.0));
    }

    #[test]
    fn a_new_team_entity_shows_an_empty_charge() {
        let (mut stage, team) = stage_with_team();

        seed_team_power(&mut stage.harness.world, team, ServerEntity::Team);

        assert_eq!(shown(&stage, team, KEY), Some(0.0));
    }

    #[test]
    fn a_moon_plant_takes_the_level_it_is_set_to() {
        let mut stage = Stage::new(&[]);
        let plant = stage.monster;
        let params = LunarisLevelParams { level: DynamicFloat::Const(-1.0) };
        let site = action(
            ActionKind::SetLunarisLevel,
            ActionParams::LunarisLevel(params),
        );

        let id = stage.ability(plant, vec![(on_added(1), site)], &[]);
        stage.invoke(plant, id, on_added(1), None, AbilityData::default());

        assert_eq!(shown(&stage, plant, LUNARIS_LEVEL), Some(-1.0));
    }
}
