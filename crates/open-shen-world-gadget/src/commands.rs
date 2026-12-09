//! World-gadget's admin command: `weather`, which moves the env animals with the climate.

use open_shen_commands::{
    ArgType, Args, Failure, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::plugin::Registrar;
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec, target_uid};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::WeatherAreaId;
use open_shen_world_scene::weather::forecast::force_forecast;
use open_shen_world_scene::weather::{ClimateType, force_climate};

use crate::env_animal::on_weather_change;

const CLIMATE_PREFIX: &str = "CLIMATE_";

pub fn commands() -> Vec<WorldCommand> {
    vec![weather()]
}

pub(crate) fn register(registrar: &mut Registrar) {
    for command in commands() {
        registrar.command(command);
    }
}

fn weather() -> WorldCommand {
    let force: WorldExec = force;
    let clear: WorldExec = clear;

    command("weather", "command.weather")
        .summary("Force the climate of the weather area a player stands in, or clear it.")
        .target(TargetRule::Online)
        .then(
            player().then(literal("clear").value().runs(clear)).then(
                arg("climate", climate())
                    .runs(force)
                    .optional(arg("forecasts", ArgType::int(0, i64::from(u32::MAX)))),
            ),
        )
}

/// `sunny` or `CLIMATE_SUNNY`; never `CLIMATE_NONE`.
fn climate() -> ArgType {
    let names: Vec<&str> = (1..).map_while(|code| ClimateType(code).name()).collect();
    ArgType::choice_prefixed(&names, CLIMATE_PREFIX)
}

fn climate_of(choice: &str) -> Option<ClimateType> {
    ClimateType::from_name(choice).filter(|climate| *climate != ClimateType::NONE)
}

/// With a count, that many of the area's forecasts take the climate too.
fn force(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let choice = args.str("climate")?;
    let climate = climate_of(choice)
        .ok_or_else(|| Failure::internal(format!("{choice} is not a climate.")))?;
    let count = args.u32_or("forecasts", 0)? as usize;
    let name = choice.trim_start_matches(CLIMATE_PREFIX).to_lowercase();

    let area = forced_area(world, player, Some(climate))?;
    let forecasts = force_forecast(world, player, climate, count);
    move_env_animals(world, player);

    Ok(Reply::success(forced(area, forecasts, &name)))
}

/// `Forced weather area 3 and its next 2 forecasts to rain.`
fn forced(area: WeatherAreaId, forecasts: usize, name: &str) -> Text {
    let line = text!("Forced weather area {area:value}", area = area.0);
    let line = match forecasts {
        0 => line,
        forecasts => {
            line.plain(" and its next ")
                .counted(forecasts as i64, "forecast", "forecasts")
        }
    };

    line.append(text!(" to {name:value}.", name))
}

fn clear(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let area = forced_area(world, player, None)?;
    move_env_animals(world, player);

    Ok(Reply::success(text!(
        "Cleared the forced climate of weather area {area:value}.",
        area = area.0
    )))
}

fn forced_area(
    world: &mut World,
    player: Entity,
    climate: Option<ClimateType>,
) -> Result<WeatherAreaId, Failure> {
    let uid = target_uid(world, player)?;

    force_climate(world, player, climate).ok_or_else(|| {
        Failure::refused(format!(
            "Player {uid} stands in no weather area. Move into one and try again."
        ))
    })
}

/// A forced climate moves the env animals of the player's scene too.
fn move_env_animals(world: &mut World, player: Entity) {
    if let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    {
        on_weather_change(world, scene);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_climate_reads_back_and_none_is_left_out() {
        let ArgType::Choice { names, prefix } = climate() else {
            panic!("not a choice");
        };

        assert_eq!(prefix.as_deref(), Some(CLIMATE_PREFIX));
        assert!(names.iter().all(|name| climate_of(name).is_some()));
        assert_eq!(climate_of("CLIMATE_SUNNY"), Some(ClimateType(1)));
        assert_eq!(climate_of("CLIMATE_NONE"), None);
    }

    #[test]
    fn a_forced_climate_styles_the_area_count_and_climate_and_reads_as_before() {
        let (area, rain) = (WeatherAreaId(3), "rain");

        assert_eq!(
            forced(area, 0, rain).to_plain(),
            "Forced weather area 3 to rain."
        );
        assert_eq!(
            forced(area, 2, rain).to_plain(),
            "Forced weather area 3 and its next 2 forecasts to rain."
        );
        assert_eq!(
            forced(area, 1, rain),
            Text::new()
                .plain("Forced weather area ")
                .value(3)
                .plain(" and its next ")
                .value(1)
                .plain(" forecast to ")
                .value(rain)
                .plain(".")
        );
    }
}
