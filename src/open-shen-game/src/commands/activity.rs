//! `actdungeon`: an activity dungeon the 7.2 client no longer starts, entered on point 0.

use std::collections::BTreeSet;

use open_shen_commands::{
    ArgType, ArgValue, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, arg, command, literal,
    player, text,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};
use open_shen_feature_activity::DungeonStart;
use open_shen_feature_activity::activities::chess::start_chess;
use open_shen_feature_activity::activities::fungus_fighter::{start_plot, start_training};
use open_shen_feature_activity::activities::irodori::start_irodori_chess;
use open_shen_feature_activity::commands::{number, refused};
use open_shen_feature_activity::dungeon_context::{
    start_char_amusement, start_effigy, start_effigy_v2, start_slab_loop,
};
use open_shen_types::{DungeonId, PointId, Retcode};

use super::line::world::uid_of;

pub(crate) fn act_dungeon() -> WorldCommand {
    let difficulty = || arg("difficulty", number());
    let dungeon = |key| arg("dungeon", ArgType::lookup(key));
    let fungus = ArgType::repeat(ArgType::lookup(LookupKey::Fungus), 1);
    let irodori_level = arg("level", ArgType::lookup(LookupKey::IrodoriLevel))
        .then(
            literal("hard")
                .value()
                .optional(numbers("cards"))
                .runs(irodori as WorldExec),
        )
        .optional(numbers("cards"))
        .runs(irodori as WorldExec);

    command("actdungeon", "command.actdungeon")
        .summary("Start an activity dungeon for a player, with the checks its start request runs.")
        .target(TargetRule::Online)
        .then(kind(
            "effigy",
            "Start an effigy challenge with its conditions.",
            arg("challenge", ArgType::lookup(LookupKey::EffigyChallenge)).then(
                difficulty()
                    .optional(numbers("conditions"))
                    .runs(effigy as WorldExec),
            ),
        ))
        .then(kind(
            "effigy2",
            "Start an effigy challenge V2 level, normal at difficulty 0.",
            arg("level", ArgType::lookup(LookupKey::Effigy2Level)).then(
                difficulty()
                    .optional(arg("skill", number()))
                    .runs(effigy_v2 as WorldExec),
            ),
        ))
        .then(kind(
            "slab",
            "Start a channeller slab loop dungeon with its conditions.",
            arg("stage", ArgType::lookup(LookupKey::SlabDungeon)).then(
                difficulty()
                    .optional(numbers("conditions"))
                    .runs(slab as WorldExec),
            ),
        ))
        .then(kind(
            "amusement",
            "Start a char amusement stage.",
            arg("stage", ArgType::lookup(LookupKey::AmusementStage)).runs(amusement as WorldExec),
        ))
        .then(kind(
            "chess",
            "Start a chess map.",
            arg("map", ArgType::lookup(LookupKey::ChessMap)).runs(chess as WorldExec),
        ))
        .then(kind(
            "irodori",
            "Start an Irodori chess level, hard for its hard map, with cards.",
            irodori_level,
        ))
        .then(kind(
            "fungus",
            "Start a fungus fighter training dungeon.",
            dungeon(LookupKey::FungusTrainingDungeon).runs(fungus_training as WorldExec),
        ))
        .then(kind(
            "fungusplot",
            "Start a fungus fighter plot dungeon with the picked fungus.",
            dungeon(LookupKey::FungusPlotDungeon)
                .then(arg("fungus", fungus).runs(fungus_plot as WorldExec)),
        ))
}

/// `<kind> <player> <values>`.
fn kind(name: &str, summary: &str, values: NodeDef<WorldExec>) -> NodeDef<WorldExec> {
    literal(name).summary(summary).then(player().then(values))
}

/// `<name>...`: one or more ids with no table of their own, such as conditions or cards.
fn numbers(name: &str) -> NodeDef<WorldExec> {
    arg(name, ArgType::repeat(number(), 1))
}

/// The ids of an optional `numbers` argument, none when the line left it out.
fn read_numbers(args: &Args, name: &str) -> Result<Vec<u32>, Failure> {
    let mistyped = || {
        Failure::internal(format!(
            "The command read the argument {name} as a list of numbers, which it is not."
        ))
    };

    let values = match args.get(name) {
        None => return Ok(Vec::new()),
        Some(ArgValue::List(values)) => values,
        Some(_) => return Err(mistyped()),
    };

    let read = |value: &ArgValue| match value {
        ArgValue::Int(number) => u32::try_from(*number).ok(),
        _ => None,
    };

    values
        .iter()
        .map(read)
        .collect::<Option<_>>()
        .ok_or_else(mistyped)
}

/// Enters the dungeon a start check passed, or answers the check's refusal.
fn enter(
    world: &mut World,
    player: Entity,
    start: Result<DungeonStart, Retcode>,
) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let start = start.map_err(|retcode| refused("start the dungeon", retcode))?;
    let dungeon = start.dungeon_id.0;
    crate::seam::enter_activity_dungeon(world, player, start, PointId(0))
        .map_err(|retcode| refused(format_args!("enter dungeon {dungeon}"), retcode))?;

    Ok(Reply::success(text!(
        "Sent player {uid:player} into dungeon {dungeon:value}.",
        uid,
        dungeon
    )))
}

fn effigy(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_effigy(
        world,
        player,
        args.id("challenge")?,
        args.u32("difficulty")?,
        read_numbers(args, "conditions")?,
    );

    enter(world, player, start)
}

fn effigy_v2(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_effigy_v2(
        world,
        player,
        args.id("level")?,
        args.u32("difficulty")?,
        args.u32_or("skill", 0)?,
    );

    enter(world, player, start)
}

fn slab(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_slab_loop(
        world,
        player,
        args.id("stage")?,
        args.u32("difficulty")?,
        read_numbers(args, "conditions")?,
    );

    enter(world, player, start)
}

fn amusement(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_char_amusement(world, player, args.id("stage")?);

    enter(world, player, start)
}

fn chess(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_chess(world, player, args.id("map")?);

    enter(world, player, start)
}

fn irodori(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let cards: BTreeSet<u32> = read_numbers(args, "cards")?.into_iter().collect();
    let start = start_irodori_chess(world, player, args.id("level")?, args.has("hard"), cards);

    enter(world, player, start)
}

fn fungus_training(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let start = start_training(world, player, DungeonId(args.id("dungeon")?));

    enter(world, player, start)
}

fn fungus_plot(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let dungeon = DungeonId(args.id("dungeon")?);
    let start = start_plot(world, player, dungeon, args.ids("fungus")?);

    enter(world, player, start)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::testing::{
        assert_canonical_round_trips, assert_split_as_listed, canonical,
    };

    /// This batch's commands as the game registers them, the plugin's included.
    fn batch() -> Vec<CommandDef<Handler>> {
        let plugin = open_shen_feature_activity::commands::all();
        let commands = std::iter::once(act_dungeon()).chain(plugin);

        commands
            .map(|command| command.map_runs(Handler::World))
            .collect()
    }

    fn line(line: &str) -> Result<String, String> {
        canonical(act_dungeon().map_runs(Handler::World), line)
    }

    #[test]
    fn actdungeon_takes_the_kind_then_the_target_then_the_dungeons_values() {
        let lines = [
            (
                "actdungeon effigy @s 1 3 22 66",
                "actdungeon effigy @s 1 3 22 66",
            ),
            ("actdungeon EFFIGY2 @s 3 2 3", "actdungeon effigy2 @s 3 2 3"),
            ("actdungeon effigy2 @s 3 0", "actdungeon effigy2 @s 3 0"),
            ("actdungeon slab @s 5 1", "actdungeon slab @s 5 1"),
            (
                "actdungeon slab @s 5 1 201 315",
                "actdungeon slab @s 5 1 201 315",
            ),
            ("actdungeon amusement @s 1", "actdungeon amusement @s 1"),
            ("actdungeon Chess @s 9999", "actdungeon chess @s 9999"),
            ("actdungeon irodori @s 1", "actdungeon irodori @s 1"),
            ("actdungeon irodori @s 1 9 7", "actdungeon irodori @s 1 9 7"),
            (
                "actdungeon irodori @s 1 HARD 9 7",
                "actdungeon irodori @s 1 hard 9 7",
            ),
            ("actdungeon fungus @s 8101", "actdungeon fungus @s 8101"),
            (
                "actdungeon FungusPlot @s 8111 1 5 9 10",
                "actdungeon fungusplot @s 8111 1 5 9 10",
            ),
        ];

        for (typed, expected) in lines {
            assert_eq!(line(typed).as_deref(), Ok(expected), "{typed}");
        }
    }

    #[test]
    fn actdungeon_refuses_the_retired_forms_and_a_bad_line() {
        let lines = [
            (
                "actdungeon effigy 1 3 22 66",
                "Error: No known player has the uid 1. Write @1 to target it anyway.",
            ),
            (
                "actdungeon @s effigy 1 3",
                "Error: Expected effigy, effigy2, slab, amusement, chess, irodori, fungus or fungusplot, but got \"@s\".",
            ),
            (
                "actdungeon irodori @s 1 --hard 9 7",
                "Error: Expected hard or <cards>, but got \"--hard\". Did you mean hard?",
            ),
            (
                "actdungeon effigy @s 1",
                "Error: Expected <difficulty> at the end of the line.",
            ),
            (
                "actdungeon slab @s 5 1 x",
                "Error: Expected a whole number for conditions, but got \"x\".",
            ),
            (
                "actdungeon effigy2 @s 3 2 3 4",
                "Error: The command ends before \"4\".",
            ),
            (
                "actdungeon chess @s",
                "Error: Expected <map> at the end of the line.",
            ),
            (
                "actdungeon fungusplot @s 8111",
                "Error: Expected <fungus> at the end of the line.",
            ),
        ];

        for (typed, expected) in lines {
            assert_eq!(line(typed).unwrap_err(), expected, "{typed}");
        }
    }

    #[test]
    fn the_activity_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(batch());
    }

    #[test]
    fn each_activity_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "actdungeon effigy @s 1 3 22 66",
            "actdungeon effigy2 Lumine 3 0",
            "actdungeon irodori @s 1 hard 9 7",
            "actdungeon fungusplot @s 8111 1 5",
            "activity score @s 2027 500",
            "activity setscorelimit @s 5111 6000",
            "chess clearmap @s",
            "chess level @100000002 3",
            "expedition start @s 11 10000002 10000007",
            "expedition reward @s 3",
            "fungus cultivate @s 10 3",
            "irodori flowerfinish @s 3",
            "rankedmatch finish @s 90402 4000",
        ];

        assert_canonical_round_trips(batch(), &lines);
    }
}
