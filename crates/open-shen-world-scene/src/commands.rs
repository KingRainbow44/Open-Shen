//! World-scene's admin command: `clock`, the in-world time of day.

use open_shen_commands::{
    ArgType, Args, Failure, Reply, TargetRule, Text, arg, command, player, text,
};
use open_shen_ecs::plugin::Registrar;
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};

use crate::error::SceneError;
use crate::world::time::{MINUTES_PER_DAY, set_game_time_by_gm};

const MINUTES_PER_HOUR: u32 = 60;

pub fn commands() -> Vec<WorldCommand> {
    vec![clock()]
}

pub(crate) fn register(registrar: &mut Registrar) {
    for command in commands() {
        registrar.command(command);
    }
}

fn clock() -> WorldCommand {
    let set: WorldExec = set_clock;

    command("clock", "command.clock")
        .summary("Move a player's in-world clock forward to a time of day.")
        .target(TargetRule::Online)
        .then(player().then(arg("time", ArgType::word("<hour>[:<minute>]")).runs(set)))
}

/// Forward to the next such minute of the day, even while the clock is locked.
fn set_clock(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let time = args.str("time")?;
    let minute_of_day = minute_of_day(time).ok_or_else(|| {
        Failure::invalid(format!(
            "\"{time}\" is not a time of day. Write it as <hour>[:<minute>], such as 6:30."
        ))
    })?;

    let minutes =
        set_game_time_by_gm(world, player, minute_of_day).map_err(|error| match error {
            SceneError::NotSceneOwner(uid) => Failure::refused(format!(
                "Player {uid} is a guest here, and only the world owner sets the clock."
            )),
            _ => Failure::refused("The target is not a player."),
        })?;

    let day = minutes / u64::from(MINUTES_PER_DAY);
    let (hour, minute) = (
        minute_of_day / MINUTES_PER_HOUR,
        minute_of_day % MINUTES_PER_HOUR,
    );

    Ok(Reply::success(clock_set(hour, minute, day)))
}

/// `Set the game clock to 06:30 of day 2.`
fn clock_set(hour: u32, minute: u32, day: u64) -> Text {
    text!(
        "Set the game clock to {time:value} of day {day:value}.",
        time = format!("{hour:02}:{minute:02}"),
        day
    )
}

/// `<hour>[:<minute>]` as a minute of the day, 00:00 to 23:59.
fn minute_of_day(time: &str) -> Option<u32> {
    let (hour, minute) = time.split_once(':').unwrap_or((time, "0"));
    let (hour, minute) = (hour.parse::<u32>().ok()?, minute.parse::<u32>().ok()?);
    if hour >= MINUTES_PER_DAY / MINUTES_PER_HOUR || minute >= MINUTES_PER_HOUR {
        return None;
    }

    Some(hour * MINUTES_PER_HOUR + minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_day_is_an_hour_or_an_hour_and_minute() {
        assert_eq!(minute_of_day("0"), Some(0));
        assert_eq!(minute_of_day("7"), Some(420));
        assert_eq!(minute_of_day("06:30"), Some(390));
        assert_eq!(minute_of_day("23:59"), Some(1439));
        for refused in ["", "24", "12:60", "7:", ":30", "x", "-1", "7.5"] {
            assert_eq!(minute_of_day(refused), None, "{refused}");
        }
    }

    #[test]
    fn the_clock_reply_styles_the_time_and_day_and_reads_as_before() {
        let set = clock_set(6, 5, 2);

        assert_eq!(set.to_plain(), "Set the game clock to 06:05 of day 2.");
        assert_eq!(
            set,
            Text::new()
                .plain("Set the game clock to ")
                .value("06:05")
                .plain(" of day ")
                .value(2)
                .plain(".")
        );
    }
}
