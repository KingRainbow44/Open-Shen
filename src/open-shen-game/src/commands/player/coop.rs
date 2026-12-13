//! `questblock` and `mpblock`: what keeps a player out of co-op.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, Reply, TargetRule, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Entity, World, target_uid};

use crate::commands::line::handler::Handler;
use crate::coop::availability::{normal_quest_block, unlock_quest_block};
use crate::coop::mp_block;

pub(in crate::commands) fn questblock() -> CommandDef<Handler> {
    command("questblock", "command.questblock")
        .summary("Let a player into co-op past their co-op blocking quests, or restore the block.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(literal("unlock").value().runs(Handler::World(unlock)))
                .then(literal("normal").value().runs(Handler::World(normal))),
        )
}

pub(in crate::commands) fn mpblock() -> CommandDef<Handler> {
    command("mpblock", "command.mpblock")
        .summary("Block a player from co-op for some seconds, kicking their guests; 0 lifts it.")
        .target(TargetRule::Online)
        .then(player().then(
            arg("seconds", ArgType::duration(0, i64::from(u32::MAX))).runs(Handler::World(block)),
        ))
}

/// Lasts until `normal` or a relog.
fn unlock(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    unlock_quest_block(world, player);

    Ok(Reply::success(text!(
        "Player {uid:player} may enter co-op past their blocking quests until {normal:command} \
         or a relog.",
        uid,
        normal = "questblock normal"
    )))
}

fn normal(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    normal_quest_block(world, player);

    Ok(Reply::success(text!(
        "Player {uid:player} is held to their co-op blocking quests again.",
        uid
    )))
}

fn block(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let seconds = args.u32("seconds")?;
    let uid = target_uid(world, player)?;
    mp_block(world, player, uid, seconds);

    Ok(Reply::success(match seconds {
        0 => text!("Lifted the co-op block of player {uid:player}.", uid),
        seconds => text!("Blocked player {uid:player} from co-op for ", uid)
            .counted(i64::from(seconds), "second", "seconds")
            .plain("."),
    }))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{Style, Text};

    use super::*;
    use crate::commands::testing::{refused, run_on, run_world_styled, unborn_world, world_args};
    use crate::coop::availability::QuestBlockUnlocked;
    use crate::coop::judge::MpBlock;

    #[test]
    fn questblock_unlock_marks_the_player_and_normal_clears_it() {
        let (mut world, player) = unborn_world();

        let unlocked = run_on(&mut world, player, questblock(), "questblock @s UNLOCK");
        let marked = world.get::<QuestBlockUnlocked>(player).is_some();
        let normal = run_on(&mut world, player, questblock(), "questblock @s normal");

        assert!(
            unlocked
                .unwrap()
                .starts_with("Player 100000001 may enter co-op past")
        );
        assert!(marked);
        assert_eq!(
            normal,
            Ok("Player 100000001 is held to their co-op blocking quests again.".to_owned())
        );
        assert!(world.get::<QuestBlockUnlocked>(player).is_none());
    }

    #[test]
    fn questblock_and_mpblock_replies_style_the_player_and_the_command() {
        let (mut world, player) = unborn_world();

        let unlocked = run_world_styled(questblock(), &mut world, player, "questblock @s unlock");
        let lifted = run_world_styled(mpblock(), &mut world, player, "mpblock @s 0");

        let unlocked = unlocked.unwrap();
        assert_eq!(unlocked[0].spans()[1].style, Style::Player);
        assert!(
            unlocked[0]
                .spans()
                .iter()
                .any(|span| span.style == Style::Command && span.text == "questblock normal")
        );
        let lifted_for = Text::new()
            .plain("Lifted the co-op block of player ")
            .player(100_000_001)
            .plain(".");
        assert_eq!(lifted, Ok(vec![lifted_for]));
    }

    #[test]
    fn mpblock_takes_seconds_and_zero_lifts_the_block() {
        let (mut world, player) = unborn_world();
        world.entity_mut(player).insert(MpBlock(60));

        let lifted = run_on(&mut world, player, mpblock(), "mpblock @s 0");

        assert_eq!(
            lifted,
            Ok("Lifted the co-op block of player 100000001.".to_owned())
        );
        assert_eq!(world.get::<MpBlock>(player).map(|block| block.0), Some(0));
        assert_eq!(
            world_args(mpblock(), "mpblock Lumine 90").u32("seconds"),
            Ok(90)
        );
        assert_eq!(
            world_args(mpblock(), "mpblock Lumine 1m30s").u32("seconds"),
            Ok(90)
        );
    }

    #[test]
    fn questblock_and_mpblock_refuse_their_retired_forms() {
        for line in [
            "questblock unlock",
            "questblock @s on",
            "questblock @s unlock normal",
        ] {
            assert!(refused(questblock(), line).starts_with("Error: "), "{line}");
        }
        for line in ["mpblock 60", "mpblock @s -1", "mpblock @s 1x"] {
            assert!(refused(mpblock(), line).starts_with("Error: "), "{line}");
        }
    }
}
