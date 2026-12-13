//! `sceneplay` and `mpplay`: a player's scene plays and their battles, and their mp plays.

use open_shen_commands::text::thousands;
use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, Text, arg, command, literal,
    player, text,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};
use open_shen_feature_match::play::mp_battle::force_match_by_gm;
use open_shen_transport::admin::AdminError;

use crate::seam::play::mp;
use crate::seam::play::mp_battle::clear_by_gm;
use crate::seam::play::scene::{GmBattle, OpenEvent, battle_by_gm, close_by_gm, open_by_gm};

/// Steps 1 to 3 start, lose and win a battle; the registry takes no literal of digits alone.
const LAST_PLAIN_STEP: i64 = 3;
/// The one step that takes a progress amount.
const PROGRESS_STEP: i64 = 4;

pub(crate) fn sceneplay() -> WorldCommand {
    let plain = arg("step", ArgType::int(1, LAST_PLAIN_STEP)).runs(battle as WorldExec);
    let amount = arg("progress", ArgType::int(0, i64::from(u32::MAX)));
    let progress = arg("step", ArgType::int(PROGRESS_STEP, PROGRESS_STEP))
        .then(amount.runs(battle as WorldExec));

    command("sceneplay", "command.sceneplay")
        .summary("Open or close one of a player's scene plays, or drive its battle.")
        .target(TargetRule::Online)
        .then(
            literal("open")
                .summary("Create, activate and open a scene play in one go.")
                .then(player().then(play().runs(scene_open as WorldExec))),
        )
        .then(
            literal("close")
                .summary("Close a scene play, interrupting its battle.")
                .then(player().then(play().runs(scene_close as WorldExec))),
        )
        .then(
            literal("battle")
                .summary("Start a battle (1), lose (2) or win (3) it, or add progress (4).")
                .then(player().then(play().then(plain).then(progress))),
        )
}

pub(crate) fn mpplay() -> WorldCommand {
    command("mpplay", "command.mpplay")
        .summary("Open, close, match or clear a player's mp plays.")
        .target(TargetRule::Online)
        .then(
            literal("open")
                .summary("Open an mp play; its entry's groups load on the own main world.")
                .then(player().then(play().runs(mp_open as WorldExec))),
        )
        .then(
            literal("close")
                .summary("Close an mp play and cancel its match.")
                .then(player().then(play().runs(mp_close as WorldExec))),
        )
        .then(
            literal("match")
                .summary("Start matching an open mp play.")
                .then(player().then(play().runs(mp_match as WorldExec))),
        )
        .then(
            literal("clear")
                .summary("Clear every mp play battle of the player.")
                .then(player().runs(mp_clear as WorldExec)),
        )
}

fn play() -> NodeDef<WorldExec> {
    arg("play", ArgType::lookup(LookupKey::MpPlay))
}

fn scene_open(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let play_id = args.id("play")?;
    let event = open_by_gm(world, player, play_id).map_err(Failure::refused)?;

    let reply = Reply::success(text!("Opened scene play {play_id:value}.", play_id));
    match event {
        OpenEvent::Raised => Ok(reply),
        OpenEvent::Deferred => {
            Ok(reply.line("Its open event waits for the main world scene to load."))
        }
    }
}

fn scene_close(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let play_id = args.id("play")?;
    close_by_gm(world, player, play_id).map_err(Failure::refused)?;

    Ok(Reply::success(text!(
        "Closed scene play {play_id:value}.",
        play_id
    )))
}

fn battle(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let step = match (args.u32("step")?, args.get("progress")) {
        (_, Some(_)) => GmBattle::Progress(args.u32("progress")?),
        (1, None) => GmBattle::Direct,
        (2, None) => GmBattle::Lose,
        (_, None) => GmBattle::Win,
    };
    let play_id = args.id("play")?;
    battle_by_gm(world, player, play_id, step).map_err(Failure::refused)?;

    let done = match step {
        GmBattle::Direct => Text::from("Started the battle of"),
        GmBattle::Lose => Text::from("Lost the battle of"),
        GmBattle::Win => Text::from("Won the battle of"),
        GmBattle::Progress(added) => text!(
            "Added {added:value} progress to the battle of",
            added = thousands(i64::from(added))
        ),
    };

    Ok(Reply::success(
        done.append(text!(" scene play {play_id:value}.", play_id)),
    ))
}

fn mp_open(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let play_id = args.id("play")?;
    mp::open(world, player, play_id).map_err(Failure::refused)?;

    Ok(Reply::success(text!(
        "Opened mp play {play_id:value}.",
        play_id
    )))
}

fn mp_close(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let play_id = args.id("play")?;
    mp::close(world, player, play_id).map_err(Failure::refused)?;

    Ok(Reply::success(text!(
        "Closed mp play {play_id:value}.",
        play_id
    )))
}

fn mp_match(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let play_id = args.id("play")?;
    let retcode = force_match_by_gm(world, player, play_id);
    if !retcode.is_success() {
        return Err(Failure::refused(
            AdminError::Rejected(retcode).message(args.locale()),
        ));
    }

    Ok(Reply::success(text!(
        "Started matching mp play {play_id:value}.",
        play_id
    )))
}

fn mp_clear(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    clear_by_gm(world, player);

    Ok(Reply::success("Cleared every mp play battle."))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use crate::commands::line::handler::Handler;
    use crate::commands::testing::parsed;

    fn sceneplay() -> CommandDef<Handler> {
        super::sceneplay().map_runs(Handler::World)
    }

    fn mpplay() -> CommandDef<Handler> {
        super::mpplay().map_runs(Handler::World)
    }

    fn refused_line(command: CommandDef<Handler>, line: &str) -> String {
        parsed(command, line).expect_err(line)
    }

    #[test]
    fn sceneplay_takes_the_verb_then_the_target_then_the_play() {
        let open = parsed(sceneplay(), "sceneplay OPEN @s 2").unwrap();
        let close = parsed(sceneplay(), "sceneplay close Lumine 2").unwrap();

        assert!(open.has("open"));
        assert_eq!(open.id("play").unwrap(), 2);
        assert!(close.has("close"));
    }

    #[test]
    fn only_the_fourth_battle_step_takes_progress_and_it_needs_one() {
        let started = parsed(sceneplay(), "sceneplay battle @s 2 1").unwrap();
        let won = parsed(sceneplay(), "sceneplay battle @s 2 3").unwrap();
        let progress = parsed(sceneplay(), "sceneplay battle @s 2 4 300").unwrap();

        assert_eq!(started.u32("step").unwrap(), 1);
        assert!(!started.has("progress"));
        assert_eq!(won.u32("step").unwrap(), 3);
        assert_eq!(progress.u32("step").unwrap(), 4);
        assert_eq!(progress.u32("progress").unwrap(), 300);
        for line in [
            "sceneplay battle 2 1",
            "sceneplay battle @s 2",
            "sceneplay battle @s 2 0",
            "sceneplay battle @s 2 5",
            "sceneplay battle @s 2 1 9",
            "sceneplay battle @s 2 3 9",
            "sceneplay battle @s 2 4",
            "sceneplay battle @s 2 4 9 9",
            "sceneplay open 2",
            "sceneplay open @s 2 3",
            "sceneplay create @s 2",
        ] {
            assert!(
                refused_line(sceneplay(), line).starts_with("Error: "),
                "{line}"
            );
        }
    }

    #[test]
    fn mpplay_takes_the_verb_then_the_target_then_the_play_or_nothing_for_clear() {
        for verb in ["open", "close", "match"] {
            let args = parsed(mpplay(), &format!("mpplay {verb} @s 1")).unwrap();
            assert!(args.has(verb), "{verb}");
            assert_eq!(args.id("play").unwrap(), 1);
        }

        assert!(parsed(mpplay(), "mpplay CLEAR @s").unwrap().has("clear"));
        for line in [
            "mpplay open 1",
            "mpplay open @s",
            "mpplay clear @s 1",
            "mpplay jump @s 1",
        ] {
            assert!(
                refused_line(mpplay(), line).starts_with("Error: "),
                "{line}"
            );
        }
    }
}
