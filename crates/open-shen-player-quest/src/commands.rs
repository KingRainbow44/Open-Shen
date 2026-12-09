//! Player-quest's admin commands: finish a talk, set daily tasks, start the Abyss war.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, Style, TargetRule, Text, arg, command, literal,
    player, text,
};
use open_shen_ecs::plugin::Registrar;
use open_shen_ecs::prelude::{Entity, GameData, World, WorldCommand, WorldExec, target_uid};
use open_shen_types::{EntityId, Retcode, TalkId, Uid};

use crate::daily::{SetTasksError, claim_by_gm, reset_vars_by_gm, set_by_gm};
use crate::exec::state::{ABYSS_WAR_STARTED, AbyssWarMap, set_abyss_war_state};
use crate::talk::on_talk;

/// In name order.
pub fn commands() -> Vec<WorldCommand> {
    vec![abysswar(), dailytask(), talk()]
}

pub(crate) fn register(registrar: &mut Registrar) {
    for command in commands() {
        registrar.command(command);
    }
}

fn talk() -> WorldCommand {
    let finish: WorldExec = finish_talk;

    command("talk", "command.talk")
        .summary("Finish a talk as the client's talk request does: its execs, then its quests.")
        .target(TargetRule::Online)
        .then(
            literal("finish")
                .then(player().then(arg("talk", ArgType::lookup(LookupKey::Talk)).runs(finish))),
        )
}

fn dailytask() -> WorldCommand {
    let set: WorldExec = set_tasks;
    let claim: WorldExec = claim;
    let reset: WorldExec = reset_vars;
    let tasks = ArgType::repeat(ArgType::lookup(LookupKey::DailyTask), 1);

    command("dailytask", "command.dailytask")
        .summary("Replace a player's daily tasks, claim their score reward or zero task variables.")
        .target(TargetRule::Online)
        .then(
            literal("set")
                .summary("Replace the daily tasks, stamped as today's refresh.")
                .then(player().then(arg("tasks", tasks).runs(set))),
        )
        .then(
            literal("claim")
                .summary("Claim the daily score reward, as the talk with Katheryne does.")
                .then(player().runs(claim)),
        )
        .then(
            literal("resetvar")
                .summary("Zero the variables of every daily task, or of one.")
                .then(
                    player()
                        .runs(reset)
                        .optional(arg("task", ArgType::lookup(LookupKey::DailyTask))),
                ),
        )
}

fn abysswar() -> WorldCommand {
    let level: WorldExec = start_level;
    let region: WorldExec = start_region;

    command("abysswar", "command.abysswar")
        .summary("Start an Abyss war level or limit region for a player.")
        .target(TargetRule::Online)
        .then(
            literal("start").then(
                player()
                    .then(
                        literal("level").value().then(
                            arg("level", ArgType::lookup(LookupKey::AbyssWarLevel)).runs(level),
                        ),
                    )
                    .then(
                        literal("region")
                            .value()
                            .then(arg("region", ArgType::int(1, i64::from(u32::MAX))).runs(region)),
                    ),
            ),
        )
}

/// `NpcTalkReq`'s `on_talk` with no NPC, so a talk setting its gadget's state fails.
fn finish_talk(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let talk = TalkId(args.id("talk")?);

    let data = world.resource::<GameData>().0.clone();
    if !data.quest().talk.talks.contains(talk) {
        return Err(Failure::not_found(format!("No talk has the id {talk}.")));
    }

    on_talk(world, player, EntityId::from_raw(0), talk).map_err(|_| {
        Failure::refused(format!("Talk {talk} stopped at a finish exec that failed."))
    })?;

    Ok(Reply::success(text!("Finished talk {talk:value}.", talk)))
}

fn set_tasks(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let ids = args.ids("tasks")?;
    let uid = target_uid(world, player)?;

    set_by_gm(world, player, &ids).map_err(|error| match error {
        SetTasksError::Unknown(id) => Failure::not_found(format!("No daily task has the id {id}.")),
        SetTasksError::NotOwnWorld => Failure::refused(format!(
            "Daily tasks belong to the world owner, and player {uid} is a guest. Run it once \
             they are back in their own world."
        )),
    })?;

    let mut line = text!("Set the daily tasks of player {uid:player} to ", uid);
    for (index, id) in ids.iter().enumerate() {
        if index > 0 {
            line.push(Style::Plain, ", ");
        }
        line.push(Style::Value, id);
    }

    Ok(Reply::success(line.plain(".")))
}

fn claim(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    let items = claim_by_gm(world, player).map_err(refused)?;

    let line = text!(
        "Claimed the daily score reward of player {uid:player}, ",
        uid
    )
    .counted(items.len() as i64, "kind of item", "kinds of item")
    .plain(".");

    Ok(Reply::success(line))
}

fn reset_vars(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let task = args.get("task").map(|_| args.id("task")).transpose()?;
    let uid = target_uid(world, player)?;
    let held = reset_vars_by_gm(world, player, task).map_err(refused)?;

    let scope = task
        .map(|task| text!(" of daily task {task:value}", task))
        .unwrap_or_default();

    Ok(match held {
        true => Reply::success(
            Text::from("Reset the daily task variables")
                .append(scope)
                .append(text!(" of player {uid:player}.", uid)),
        ),
        false => Reply::info(
            text!("Player {uid:player} holds no daily task variables", uid)
                .append(scope)
                .plain(" to reset."),
        ),
    })
}

/// Starts it as its start requests do, with none of their checks.
fn start_level(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let level = args.id("level")?;
    let uid = start(world, player, AbyssWarMap::Level, level)?;

    Ok(Reply::success(text!(
        "Started Abyss war level {level:value} for player {uid:player}.",
        level,
        uid
    )))
}

fn start_region(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let region = args.u32("region")?;
    let uid = start(world, player, AbyssWarMap::LimitRegion, region)?;

    Ok(Reply::success(text!(
        "Started Abyss war limit region {region:value} for player {uid:player}.",
        region,
        uid
    )))
}

fn start(world: &mut World, player: Entity, map: AbyssWarMap, id: u32) -> Result<Uid, Failure> {
    let uid = target_uid(world, player)?;
    set_abyss_war_state(world, player, map, &[id], ABYSS_WAR_STARTED);

    Ok(uid)
}

fn refused(retcode: Retcode) -> Failure {
    Failure::refused(retcode.refusal())
}

#[cfg(test)]
mod tests {
    use open_shen_commands::ArgValue;

    use super::*;
    use crate::testing::Harness;

    #[test]
    fn an_abyss_war_start_styles_the_level_as_a_value_and_the_uid_as_a_player() {
        let mut harness = Harness::new();
        let player = harness.player;
        let uid = target_uid(&harness.world, player).unwrap();
        let args: Args = [("level", ArgValue::Id(10))].into_iter().collect();

        let started = start_level(&mut harness.world, player, &args).unwrap();

        assert_eq!(
            started.lines[0],
            text!(
                "Started Abyss war level {level:value} for player {uid:player}.",
                level = 10,
                uid
            )
        );
        assert_eq!(
            started.lines[0].to_plain(),
            format!("Started Abyss war level 10 for player {uid}.")
        );
    }
}
