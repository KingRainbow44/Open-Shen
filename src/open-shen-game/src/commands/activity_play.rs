//! Activity commands that drive a play or a request the 7.2 client has no command id for.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, arg, command, literal, player,
    text,
};
use open_shen_ecs::prelude::{Entity, World, WorldCommand, WorldExec};
use open_shen_feature_activity::activities::fungus_fighter::training::{
    TrainingRuntime, clear_snapshot,
};
use open_shen_feature_activity::commands::{number, refused};
use open_shen_proto::game::{
    CustomGadgetTreeInfo, VintageDecorateBoothReq, WinterCampEditSnowmanCombinationReq,
};
use open_shen_types::{DungeonId, Uid};
use open_shen_world_gadget::custom_gadget::tree::TreeNode;
use open_shen_world_play::multistage;
use open_shen_world_play::multistage::hide_and_seek::{HideAndSeekPlay, HideAndSeekStage};

use super::line::world::uid_of;
use crate::seam::activity::hide_and_seek::{
    running_play, start_hide_and_seek, start_hide_and_seek_by_match, world_team,
};
use crate::seam::activity::{fungus_training, vintage, winter_camp};

/// `fungustrain`, `hideandseek`, `vintage` and `wintercamp`, in name order.
pub(crate) fn commands() -> Vec<WorldCommand> {
    vec![fungus_train(), hide_and_seek(), vintage(), winter_camp()]
}

fn fungus_train() -> WorldCommand {
    let fight = arg("fight", ArgType::word("<fungus_id,...>"))
        .optional(arg("backup", ArgType::word("<backup_id,...>")))
        .runs(select_fungus as WorldExec);

    command("fungustrain", "command.fungustrain")
        .summary("Pick, back up or clear a player's fungus training run, as its requests would.")
        .target(TargetRule::Online)
        .then(
            literal("select")
                .summary("Pick the fungus to fight and their backups.")
                .then(player().then(fight)),
        )
        .then(
            literal("backup")
                .summary("Send in a backup fungus.")
                .then(
                    player().then(
                        arg("fungus", ArgType::lookup(LookupKey::Fungus))
                            .runs(send_backup as WorldExec),
                    ),
                ),
        )
        .then(
            literal("clear")
                .summary("Clear the training snapshot of a dungeon.")
                .then(
                    player().then(
                        arg("dungeon", ArgType::lookup(LookupKey::FungusTrainingDungeon))
                            .runs(clear_training as WorldExec),
                    ),
                ),
        )
}

fn hide_and_seek() -> WorldCommand {
    let map = || arg("map", ArgType::lookup(LookupKey::HideAndSeekMap));

    command("hideandseek", "command.hideandseek")
        .summary("Start a hide and seek play on a map, or end its stage or the play.")
        .target(TargetRule::Online)
        .then(
            literal("start")
                .summary("Start a play for the players in the world.")
                .then(player().then(map().runs(start_play as WorldExec))),
        )
        .then(
            literal("match")
                .summary("Start a play for the world's players as a match's team.")
                .then(player().then(
                    map().then(arg("match", number()).runs(start_matched_play as WorldExec)),
                )),
        )
        .then(
            literal("endstage")
                .summary("End the play's stage as a success.")
                .then(player().runs(end_stage as WorldExec)),
        )
        .then(
            literal("end")
                .summary("End the play, unless it is settling.")
                .then(player().runs(end_play as WorldExec)),
        )
}

fn vintage() -> WorldCommand {
    let stage = arg("stage", ArgType::lookup(LookupKey::VintageHunt));

    command("vintage", "command.vintage")
        .summary("Decorate a Vintage market booth or start a hunting stage, as the requests would.")
        .target(TargetRule::Online)
        .then(
            literal("booth")
                .summary("Decorate a booth with a tree of parts.")
                .then(player().then(tree_edit(decorate_booth))),
        )
        .then(
            literal("hunt")
                .summary("Start a hunting stage.")
                .then(player().then(stage.runs(start_hunt as WorldExec))),
        )
}

fn winter_camp() -> WorldCommand {
    command("wintercamp", "command.wintercamp")
        .summary("Edit a winter camp snowman, as the request would.")
        .target(TargetRule::Online)
        .then(
            literal("snowman")
                .summary("Edit a snowman with a tree of parts.")
                .then(player().then(tree_edit(edit_snowman))),
        )
}

/// `1,5,9`: fungus ids, as the training's select request lists them.
fn fungus_ids(word: &str) -> Result<Vec<u32>, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not a list of fungus ids. Write the ids joined by commas, such as 1,5."
        ))
    };

    word.split(',')
        .map(|id| id.trim().parse::<u32>().map_err(|_| bad()))
        .collect()
}

/// `-1:10092:Shed`: the parent's index (-1 for the root), the part's config id and its slot.
fn tree_node(word: &str) -> Result<TreeNode, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not a tree node. Write it as <parent_index>:<config_id>:<slot>, such \
             as -1:10092:Shed."
        ))
    };

    let mut parts = word.splitn(3, ':');
    let (Some(parent), Some(config), Some(slot)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };

    Ok(TreeNode {
        parent_index: parent.parse().map_err(|_| bad())?,
        config_id: config.parse().map_err(|_| bad())?,
        slot: slot.to_owned(),
    })
}

/// The tree a booth or snowman edit sends, from the line's optional `nodes`.
fn tree_info(args: &Args) -> Result<CustomGadgetTreeInfo, Failure> {
    let nodes = args.strs("nodes")?.into_iter().map(tree_node);
    let nodes = nodes.collect::<Result<Vec<_>, _>>()?;

    Ok(CustomGadgetTreeInfo {
        node_list: nodes.iter().map(TreeNode::to_client).collect(),
        ..CustomGadgetTreeInfo::default()
    })
}

/// `<entity> [<parent_index>:<config_id>:<slot>...]`.
fn tree_edit(exec: WorldExec) -> NodeDef<WorldExec> {
    let nodes = ArgType::repeat(ArgType::word("<parent_index>:<config_id>:<slot>"), 1);

    arg("entity", number())
        .optional(arg("nodes", nodes))
        .runs(exec)
}

/// Training skips a pick or backup it can't take without a word, so we check first.
fn check_select(uid: Uid, runtime: Option<&TrainingRuntime>) -> Result<(), Failure> {
    let runtime = runtime.ok_or_else(|| no_training_run(uid))?;
    if runtime.has_selected() {
        return Err(Failure::refused(format!(
            "Player {uid} has already picked the fungus of this training round. Pick again in \
             the next round."
        )));
    }

    Ok(())
}

fn check_backup(uid: Uid, runtime: Option<&TrainingRuntime>) -> Result<(), Failure> {
    let runtime = runtime.ok_or_else(|| no_training_run(uid))?;
    if !runtime.has_selected() {
        return Err(Failure::refused(format!(
            "Player {uid} has picked no fungus for this training round. Pick them with \
             fungustrain select first."
        )));
    }

    if runtime.has_used_backup() {
        return Err(Failure::refused(format!(
            "Player {uid} has already sent in the backup fungus of this run, and a run takes \
             one."
        )));
    }

    Ok(())
}

fn no_training_run(uid: Uid) -> Failure {
    Failure::refused(format!(
        "Player {uid} is not in a fungus training run. Enter one with actdungeon fungus first."
    ))
}

fn select_fungus(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    check_select(uid, world.get::<TrainingRuntime>(player))?;

    let fight = fungus_ids(args.str("fight")?)?;
    let backup = match args.get("backup") {
        Some(_) => fungus_ids(args.str("backup")?)?,
        None => Vec::new(),
    };

    fungus_training::select(world, player, &fight, &backup)
        .map_err(|retcode| refused("pick the training fungus", retcode))?;

    let backup = match backup.is_empty() {
        true => "none".to_owned(),
        false => joined(&backup),
    };

    Ok(Reply::success(text!(
        "Picked fungus {fight:value} to fight, with {backup:value} as backup.",
        fight = joined(&fight),
        backup
    )))
}

fn joined(ids: &[u32]) -> String {
    let ids: Vec<String> = ids.iter().map(u32::to_string).collect();

    ids.join(", ")
}

fn send_backup(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    check_backup(uid, world.get::<TrainingRuntime>(player))?;

    let fungus = args.id("fungus")?;
    fungus_training::use_backup(world, player, fungus)
        .map_err(|retcode| refused(format_args!("send in backup fungus {fungus}"), retcode))?;

    Ok(Reply::success(text!(
        "Sent in backup fungus {fungus:value}.",
        fungus
    )))
}

fn clear_training(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let dungeon = args.id("dungeon")?;
    clear_snapshot(world, player, DungeonId(dungeon)).map_err(|retcode| {
        refused(
            format_args!("clear the training snapshot of dungeon {dungeon}"),
            retcode,
        )
    })?;

    Ok(Reply::success(text!(
        "Cleared the training snapshot of dungeon {dungeon:value}.",
        dungeon
    )))
}

fn start_play(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let map = args.id("map")?;
    let index = start_hide_and_seek(world, player, map)
        .map_err(|retcode| refused(format_args!("start hide and seek on map {map}"), retcode))?;

    Ok(Reply::success(text!(
        "Started hide and seek play {index:value} on map {map:value}.",
        index,
        map
    )))
}

/// The world's players as a match's team, so the play carries the match id.
fn start_matched_play(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let map = args.id("map")?;
    let match_id = args.u32("match")?;
    let team = world_team(world);
    let index =
        start_hide_and_seek_by_match(world, player, match_id, map, &team).map_err(|retcode| {
            refused(
                format_args!("start hide and seek on map {map} for match {match_id}"),
                retcode,
            )
        })?;

    Ok(Reply::success(text!(
        "Started hide and seek play {index:value} on map {map:value} for match {match_id:value}.",
        index,
        map,
        match_id
    )))
}

fn end_stage(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let play = running(world, player)?;
    multistage::end_stage(world, play, true);

    Ok(Reply::success(
        "Ended the hide and seek stage as a success.",
    ))
}

fn end_play(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let play = running(world, player)?;
    let stage = world.get::<HideAndSeekPlay>(play).map(|held| held.stage);
    // A settling play finishes on its own.
    if stage == Some(HideAndSeekStage::Settle) {
        return Ok(Reply::info(
            "The hide and seek play is settling and ends on its own.",
        ));
    }

    multistage::end(world, play, false);

    Ok(Reply::success("Ended the hide and seek play."))
}

fn running(world: &World, player: Entity) -> Result<Entity, Failure> {
    let uid = uid_of(world, player)?;

    running_play(world, player).ok_or_else(|| {
        Failure::not_found(format!(
            "No hide and seek play is running for player {uid}. Start one first."
        ))
    })
}

fn decorate_booth(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let entity_id = args.u32("entity")?;
    let req = VintageDecorateBoothReq {
        entity_id,
        combination_info: Some(tree_info(args)?),
        ..VintageDecorateBoothReq::default()
    };

    vintage::decorate(world, player, &req)
        .map_err(|retcode| refused(format_args!("decorate booth {entity_id}"), retcode))?;

    Ok(Reply::success(text!(
        "Decorated booth {entity_id:value}.",
        entity_id
    )))
}

fn start_hunt(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let uid = uid_of(world, player)?;
    let stage = args.id("stage")?;
    vintage::start_hunting_gallery(world, player, stage)
        .map_err(|retcode| refused(format_args!("start hunting stage {stage}"), retcode))?;

    Ok(Reply::success(text!(
        "Sent player {uid:player} to hunting stage {stage:value}.",
        uid,
        stage
    )))
}

fn edit_snowman(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let entity_id = args.u32("entity")?;
    let req = WinterCampEditSnowmanCombinationReq {
        entity_id,
        combination_info: Some(tree_info(args)?),
        ..WinterCampEditSnowmanCombinationReq::default()
    };

    winter_camp::edit(world, player, &req)
        .map_err(|retcode| refused(format_args!("edit snowman {entity_id}"), retcode))?;

    Ok(Reply::success(text!(
        "Edited snowman {entity_id:value}.",
        entity_id
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::testing::{
        assert_canonical_round_trips, assert_split_as_listed, canonical,
    };

    fn batch() -> Vec<CommandDef<Handler>> {
        let commands = commands().into_iter();

        commands
            .map(|command| command.map_runs(Handler::World))
            .collect()
    }

    fn line(typed: &str) -> Result<String, String> {
        let name = typed.split(' ').next().unwrap_or_default();
        let command = batch().into_iter().find(|command| command.name() == name);

        canonical(command.expect("a command of this batch"), typed)
    }

    #[test]
    fn each_play_command_takes_its_subcommand_then_the_target_then_its_values() {
        let lines = [
            (
                "fungustrain select @s 1,5 9",
                r#"fungustrain select @s "1,5" "9""#,
            ),
            ("fungustrain SELECT @s 1", r#"fungustrain select @s "1""#),
            ("fungustrain backup @s 9", "fungustrain backup @s 9"),
            ("fungustrain clear @s 8101", "fungustrain clear @s 8101"),
            (
                "hideandseek start @s 1001039",
                "hideandseek start @s 1001039",
            ),
            (
                "hideandseek match @s 1001039 1001",
                "hideandseek match @s 1001039 1001",
            ),
            ("hideandseek ENDSTAGE @s", "hideandseek endstage @s"),
            ("hideandseek end @s", "hideandseek end @s"),
            (
                "vintage booth @s 33554433 -1:10092:Shed 0:374702:Deco1",
                r#"vintage booth @s 33554433 "-1:10092:Shed" "0:374702:Deco1""#,
            ),
            ("vintage booth @s 33554433", "vintage booth @s 33554433"),
            ("vintage hunt @s 2", "vintage hunt @s 2"),
            (
                "wintercamp snowman @s 33554433 -1:1:Head 0:2:Hat",
                r#"wintercamp snowman @s 33554433 "-1:1:Head" "0:2:Hat""#,
            ),
        ];

        for (typed, expected) in lines {
            assert_eq!(line(typed).as_deref(), Ok(expected), "{typed}");
        }
    }

    #[test]
    fn the_retired_play_forms_and_lines_missing_a_value_are_refused() {
        let lines = [
            (
                "fungustrain select 1,5 9",
                "Error: No online player is called \"1,5\".",
            ),
            (
                "fungustrain backup @s",
                "Error: Expected <fungus> at the end of the line.",
            ),
            (
                "hideandseek start 1001039",
                "Error: No known player has the uid 1001039. Write @1001039 to target it anyway.",
            ),
            (
                "hideandseek match @s 1",
                "Error: Expected <match> at the end of the line.",
            ),
            (
                "hideandseek end @s 1",
                "Error: The command ends before \"1\".",
            ),
            (
                "vintage hunt 1",
                "Error: No known player has the uid 1. Write @1 to target it anyway.",
            ),
            (
                "wintercamp snowman @s",
                "Error: Expected <entity> at the end of the line.",
            ),
            (
                "wintercamp @s snowman 1",
                "Error: Expected snowman, but got \"@s\".",
            ),
        ];

        for (typed, expected) in lines {
            assert_eq!(line(typed).unwrap_err(), expected, "{typed}");
        }
    }

    #[test]
    fn a_pick_or_backup_training_would_skip_is_refused() {
        const UID: Uid = Uid(100_000_002);
        let fresh = TrainingRuntime::default();
        let refusal = |checked: Result<(), Failure>| checked.unwrap_err().text.to_plain();

        assert_eq!(
            refusal(check_select(UID, None)),
            "Player 100000002 is not in a fungus training run. Enter one with actdungeon fungus \
             first."
        );
        assert_eq!(check_select(UID, Some(&fresh)), Ok(()));
        assert_eq!(
            refusal(check_backup(UID, Some(&fresh))),
            "Player 100000002 has picked no fungus for this training round. Pick them with \
             fungustrain select first."
        );
    }

    #[test]
    fn a_fungus_list_takes_ids_joined_by_commas() {
        assert_eq!(fungus_ids("1, 5,9").ok(), Some(vec![1, 5, 9]));

        let bad = fungus_ids("1,x").unwrap_err().text.to_plain();

        assert!(
            bad.starts_with("\"1,x\" is not a list of fungus ids."),
            "{bad}"
        );
    }

    #[test]
    fn a_tree_node_reads_its_parent_its_config_and_its_slot() {
        let shed = TreeNode {
            parent_index: -1,
            config_id: 10092,
            slot: "Shed".to_owned(),
        };

        assert_eq!(tree_node("-1:10092:Shed").ok(), Some(shed));
        for bad in ["-1:x:Shed", "Head", "0:2"] {
            assert!(tree_node(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_activity_play_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(batch());
    }

    #[test]
    fn each_activity_play_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "fungustrain select @s 1,5 9",
            "fungustrain clear Lumine 8101",
            "hideandseek match @s 1001039 1001",
            "hideandseek endstage @s",
            "vintage booth @s 33554433 -1:10092:Shed 0:374702:Deco1",
            "vintage hunt @100000002 2",
            "wintercamp snowman @s 33554433 -1:1:Head",
        ];

        assert_canonical_round_trips(batch(), &lines);
    }
}
