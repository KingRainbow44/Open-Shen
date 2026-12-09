//! `chatban` and `relog`: keep a player out of chat, or send them back to log in.

use open_shen_commands::{
    ArgType, Args, Failure, Reply, TargetRule, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{
    Entity, Recipient, WallClock, World, WorldCommand, WorldExec, send, target_uid,
};
use open_shen_proto::game::ClientReconnectNotify;

use crate::basic::ChatBlock;

pub(super) fn chatban() -> WorldCommand {
    let ban: WorldExec = ban;
    let lift: WorldExec = lift;

    command("chatban", "command.chatban")
        .summary("Keep a player out of world and private chat for some seconds, or lift it.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(arg("seconds", ArgType::duration(1, i64::from(u32::MAX))).runs(ban))
                .then(literal("off").value().runs(lift)),
        )
}

pub(super) fn relog() -> WorldCommand {
    let relog: WorldExec = send_back;

    command("relog", "command.relog")
        .alias("reconnect")
        .summary("Make a player's client reconnect and log in again by itself.")
        .target(TargetRule::Online)
        .then(player().runs(relog))
}

fn ban(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let seconds = args.u32("seconds")?;
    let uid = target_uid(world, player)?;

    let now = world.resource::<WallClock>().now().as_secs();
    let end_secs = u32::try_from(now)
        .unwrap_or(u32::MAX)
        .saturating_add(seconds);
    world.entity_mut(player).insert(ChatBlock { end_secs });

    let line = text!("Banned player {uid:player} from chat for ", uid)
        .counted(i64::from(seconds), "second", "seconds")
        .plain(".");

    Ok(Reply::success(line))
}

fn lift(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    world.entity_mut(player).insert(ChatBlock::default());

    Ok(Reply::success(text!(
        "Lifted the chat ban of player {uid:player}.",
        uid
    )))
}

/// The client logs out and back in by itself.
fn send_back(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    send(
        world,
        Recipient::Player(uid),
        ClientReconnectNotify::default(),
    );

    Ok(Reply::success(text!(
        "Told the client of player {uid:player} to reconnect, so it logs in again by itself.",
        uid
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, Text};

    use super::*;
    use crate::basic::testing::{Harness, NOW};

    #[test]
    fn chatban_ends_the_given_seconds_from_now_and_off_lifts_it() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        let seconds: Args = [("seconds", ArgValue::Int(60))].into_iter().collect();

        let banned = ban(&mut harness.world, player, &seconds).unwrap();
        let block = harness.world.get::<ChatBlock>(player).copied();
        lift(&mut harness.world, player, &Args::default()).unwrap();

        let end_secs = u32::try_from(NOW.0 / 1000).unwrap() + 60;
        assert!(
            banned.lines[0]
                .to_plain()
                .ends_with("from chat for 60 seconds.")
        );
        assert_eq!(
            banned.lines[0],
            Text::new()
                .plain("Banned player ")
                .player(target_uid(&harness.world, player).unwrap())
                .plain(" from chat for ")
                .value(60)
                .plain(" seconds.")
        );
        assert_eq!(block, Some(ChatBlock { end_secs }));
        assert_eq!(
            harness.world.get::<ChatBlock>(player),
            Some(&ChatBlock::default())
        );
    }
}
