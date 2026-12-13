//! `rolecombat`: settle the Imaginarium Theater act a player stands in, or clear their run.

use open_shen_commands::{Args, Failure, Reply, TargetRule, command, literal, player, text};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};

use super::line::world::uid_of;

pub(crate) fn role_combat() -> WorldCommand {
    command("rolecombat", "command.rolecombat")
        .summary("Win the Imaginarium Theater act a player stands in, or clear their run.")
        .target(TargetRule::Online)
        .then(
            literal("win")
                .summary("Settle the act as won, as its pass would.")
                .then(player().runs(win as WorldExec)),
        )
        .then(
            literal("reset")
                .summary("Clear the player's Theater run.")
                .then(player().runs(reset as WorldExec)),
        )
}

/// A test hook while the act scenes have no group scripts: the act settles won.
fn win(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let dungeon =
        crate::seam::role_combat::win_act_by_gm(world, player).map_err(Failure::refused)?;

    Ok(Reply::success(text!(
        "Settled act dungeon {dungeon:value} as won.",
        dungeon = dungeon.0
    )))
}

fn reset(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    if !open_shen_feature_role_combat::reset_run(world, player) {
        return Err(Failure::not_found(format!(
            "Player {uid} has no Imaginarium Theater run to clear. A run starts at the Theater \
             lounge."
        )));
    }

    Ok(Reply::success(text!(
        "Cleared the Imaginarium Theater run of player {uid:player}.",
        uid
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::testing::{
        assert_canonical_round_trips, assert_split_as_listed, canonical,
    };

    fn line(typed: &str) -> Result<String, String> {
        canonical(role_combat().map_runs(Handler::World), typed)
    }

    #[test]
    fn rolecombat_takes_win_or_reset_then_the_target() {
        assert_eq!(
            line("rolecombat win @s").as_deref(),
            Ok("rolecombat win @s")
        );
        assert_eq!(
            line("rolecombat RESET Lumine").as_deref(),
            Ok("rolecombat reset @100000002")
        );
        let lines = [
            (
                "rolecombat win",
                "Error: This command needs a target. Type @s, a uid or a nickname, or remember \
                 one with target.",
            ),
            (
                "rolecombat @s win",
                "Error: Expected win or reset, but got \"@s\".",
            ),
            (
                "rolecombat reset @s 1",
                "Error: The command ends before \"1\".",
            ),
        ];

        for (typed, expected) in lines {
            assert_eq!(line(typed).unwrap_err(), expected, "{typed}");
        }
    }

    #[test]
    fn rolecombat_splits_as_the_grant_migration_lists() {
        assert_split_as_listed(vec![role_combat().map_runs(Handler::World)]);
    }

    #[test]
    fn rolecombat_canonical_lines_parse_back_to_the_same_args() {
        let lines = ["rolecombat win @s", "rolecombat reset @100000002"];

        assert_canonical_round_trips(vec![role_combat().map_runs(Handler::World)], &lines);
    }
}
