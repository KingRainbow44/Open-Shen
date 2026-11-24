use open_shen_ecs::ids::owner_of;
use open_shen_ecs::prelude::*;
use open_shen_ecs::seam::Avatar;
use open_shen_resources::{ActionParams, ConfigAction, json_climate_type_code};
use open_shen_types::SceneId;
use open_shen_world_scene::climate::{change_climate_meter, reset_climate_meter};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::{InScene, WeatherAreaId};
use open_shen_world_scene::scene::SceneRoot;
use open_shen_world_scene::weather::{
    AbilityClimate, ClimateType, PlayerWeather, set_ability_climate, weather_area_by_position,
};
use tracing::debug;

use crate::exec::{ExecCtx, ExecError, eval};

/// Official `addClimateMeterHandler` on the target's player.
pub(super) fn add_climate_meter(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::ClimateMeter(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some((player, _)) = owner_of(world, ctx.target) else {
        return Ok(());
    };
    let Some(climate_type) = json_climate_type_code(&params.climate_type) else {
        debug!("climate type {} has no known code", params.climate_type);
        return Ok(());
    };

    let delta = eval(world, ctx, &action.type_name, &params.value);
    change_climate_meter(world, player, climate_type, delta);
    Ok(())
}

/// Official `resetClimateMeterHandler` on the target's player.
pub(super) fn reset_climate_meter_of_target(
    world: &mut World,
    ctx: &ExecCtx,
    _: &ConfigAction,
) -> Result<(), ExecError> {
    if let Some((player, _)) = owner_of(world, ctx.target) {
        reset_climate_meter(world, player);
    }
    Ok(())
}

/// Official `changeEnviroWeatherHander`: the named area, else the avatar's player's, else the one
/// at the entity's position.
pub(super) fn change_enviro_weather(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::EnviroWeather(params) = &action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    let Some((scene, area)) = enviro_area(world, ctx, params.area_id) else {
        debug!(
            "{}: no weather area {} to change",
            ctx.entity, params.area_id
        );
        return Ok(());
    };

    let ability = AbilityClimate {
        climate: ClimateType(params.climate_type),
        trans_duration_s: params.trans_duration_s,
    };
    if let Err(error) = set_ability_climate(world, scene, area, ability) {
        debug!("{}: weather area {area:?} not changed: {error}", ctx.entity);
    }
    Ok(())
}

/// The scene and height area `ChangeEnviroWeather` names, `area_id` 0 resolving as official.
fn enviro_area(world: &World, ctx: &ExecCtx, area_id: u32) -> Option<(SceneId, WeatherAreaId)> {
    let scene_entity = world.get::<InScene>(ctx.entity)?.scene;
    let scene = world.get::<SceneRoot>(scene_entity)?.id;
    if area_id != 0 {
        return Some((scene, WeatherAreaId(area_id)));
    }

    let player = owner_of(world, ctx.entity).map(|(player, _)| player);
    if let (Some(_), Some(player)) = (world.get::<Avatar>(ctx.entity), player) {
        let area = world.get::<PlayerWeather>(player)?.area;
        return (area != WeatherAreaId::default()).then_some((scene, area));
    }
    let pos = world.get::<Transform>(ctx.entity)?.pos;
    weather_area_by_position(world, scene, pos).map(|area| (scene, area))
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::SceneAreaWeatherNotify;
    use open_shen_resources::{
        ActionKind, ClimateMeterParams, DynamicFloat, EnviroWeatherParams, Site,
    };
    use open_shen_types::FightProp;
    use open_shen_world_scene::climate::ClimateMeter;
    use open_shen_world_scene::config::WorldSceneConfig;

    use super::*;
    use crate::exec::mixins::hook_ctx;
    use crate::exec::testing::{Stage, action};
    use crate::testing::OWNER;

    const COLD: u32 = 1;
    const COLD_HIDE_AND_SEEK: u32 = 14;

    fn config(kind: ActionKind, params: ActionParams) -> ConfigAction {
        let Site::Action(action) = action(kind, params) else {
            unreachable!()
        };
        action
    }

    fn add(climate_type: &str, value: f32) -> ConfigAction {
        let params = ClimateMeterParams {
            climate_type: climate_type.to_owned(),
            value: DynamicFloat::Const(value),
        };
        config(
            ActionKind::AddClimateMeter,
            ActionParams::ClimateMeter(params),
        )
    }

    fn metered_stage() -> (Stage, ExecCtx<'static>) {
        let mut stage = Stage::new(&[(FightProp::BaseHp, 100.0)]);
        let avatar = stage.avatar;
        let id = stage.ability(avatar, Vec::new(), &[]);
        let mut config = stage.harness.world.resource_mut::<WorldSceneConfig>();
        config.climate_meter = true;
        (stage, hook_ctx(avatar, avatar, id, None))
    }

    fn meter(stage: &mut Stage) -> Option<(u32, f32)> {
        let player = stage.harness.player(OWNER);
        let meter = stage.harness.world.get::<ClimateMeter>(player)?;
        Some((meter.climate_type, meter.meter))
    }

    #[test]
    fn add_climate_meter_moves_the_target_players_meter() {
        let (mut stage, ctx) = metered_stage();

        add_climate_meter(&mut stage.harness.world, &ctx, &add("Cold", 30.0)).unwrap();
        add_climate_meter(&mut stage.harness.world, &ctx, &add("Cold", -5.0)).unwrap();

        assert_eq!(meter(&mut stage), Some((COLD, 25.0)));
    }

    #[test]
    fn a_climate_type_with_no_known_code_moves_nothing() {
        let (mut stage, ctx) = metered_stage();

        let world = &mut stage.harness.world;
        add_climate_meter(world, &ctx, &add("Lukewarm", 30.0)).unwrap();

        assert_eq!(meter(&mut stage), None);
    }

    #[test]
    fn the_hide_and_seek_cold_moves_the_meter_under_its_client_code() {
        let (mut stage, ctx) = metered_stage();

        let world = &mut stage.harness.world;
        add_climate_meter(world, &ctx, &add("ColdHideAndSeek", 30.0)).unwrap();

        assert_eq!(meter(&mut stage), Some((COLD_HIDE_AND_SEEK, 30.0)));
    }

    #[test]
    fn reset_climate_meter_drains_the_target_players_meter() {
        let (mut stage, ctx) = metered_stage();
        add_climate_meter(&mut stage.harness.world, &ctx, &add("Cold", 30.0)).unwrap();

        let reset = config(ActionKind::ResetClimateMeter, ActionParams::None);
        reset_climate_meter_of_target(&mut stage.harness.world, &ctx, &reset).unwrap();

        assert_eq!(meter(&mut stage), Some((0, 0.0)));
    }

    #[test]
    fn change_enviro_weather_on_an_area_the_scene_lacks_changes_nothing() {
        let (mut stage, ctx) = metered_stage();
        stage.harness.clear_sent();
        let params = EnviroWeatherParams {
            area_id: 99,
            climate_type: 5,
            trans_duration_s: 2.0,
        };
        let weather = config(
            ActionKind::ChangeEnviroWeather,
            ActionParams::EnviroWeather(params),
        );

        change_enviro_weather(&mut stage.harness.world, &ctx, &weather).unwrap();

        assert!(stage.harness.sent::<SceneAreaWeatherNotify>().is_empty());
    }

    #[test]
    fn change_enviro_weather_without_an_area_reads_the_avatars_player() {
        let (mut stage, ctx) = metered_stage();
        let player = stage.harness.player(OWNER);
        let area = WeatherAreaId(7);
        let standing = PlayerWeather {
            area,
            ..PlayerWeather::default()
        };
        stage.harness.world.entity_mut(player).insert(standing);
        let params = EnviroWeatherParams {
            area_id: 0,
            climate_type: 5,
            trans_duration_s: 2.0,
        };
        let weather = config(
            ActionKind::ChangeEnviroWeather,
            ActionParams::EnviroWeather(params),
        );

        let resolved = enviro_area(&stage.harness.world, &ctx, 0);

        assert_eq!(resolved.map(|(_, area)| area), Some(area));
        change_enviro_weather(&mut stage.harness.world, &ctx, &weather).unwrap();
    }
}
