//! The activity commands this plugin registers, each run on its target's world.

use std::fmt::Display;

use open_shen_commands::text::thousands;
use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::*;
use open_shen_types::{AvatarId, Retcode};

use crate::activities::chess::{clear_finished_maps_by_gm, finish_map_by_gm, set_level_by_gm};
use crate::activities::expedition::path::{self, PathStart};
use crate::activities::fungus_fighter::{capture_by_gm, cultivate_by_gm};
use crate::activities::irodori::finish_flower_theme_by_gm;
use crate::ids::ActivityId;
use crate::play::level::ranked_match_settled;
use crate::progress::score::{add_score_by_gm, set_score_limit_by_gm};
use crate::record::Activities;

/// Every command the plugin registers, in name order.
pub fn all() -> Vec<WorldCommand> {
    vec![
        activity(),
        chess(),
        expedition(),
        fungus(),
        irodori(),
        ranked_match(),
    ]
}

/// `The game refused to start the dungeon (retcode 9184, RET_CHESS_TEACH_MAP_UNFINISHED).`
pub fn refused(action: impl Display, retcode: Retcode) -> Failure {
    Failure::refused(format!("The game refused to {action} ({retcode})."))
}

/// Any value a `u32` holds; the activity checks it against its own rows.
pub fn number() -> ArgType {
    ArgType::int(0, i64::from(u32::MAX))
}

fn activity() -> WorldCommand {
    let activity = || arg("activity", ArgType::lookup(LookupKey::Activity));

    command("activity", "command.activity")
        .summary("Add score to a player's opening activity, or set its score limit.")
        .target(TargetRule::Online)
        .then(
            literal("score")
                .summary("Add score, up to the activity's score limit.")
                .then(
                    player().then(
                        activity().then(
                            arg("amount", ArgType::int(1, i64::from(u32::MAX)))
                                .runs(add_score as WorldExec),
                        ),
                    ),
                ),
        )
        .then(
            literal("setscorelimit")
                .summary("Set the activity's score limit.")
                .then(player().then(
                    activity().then(arg("limit", number()).runs(set_score_limit as WorldExec)),
                )),
        )
}

fn chess() -> WorldCommand {
    let map = arg("map", ArgType::lookup(LookupKey::ChessMap));

    command("chess", "command.chess")
        .summary("Finish or clear a player's chess maps, or set their chess level.")
        .target(TargetRule::Online)
        .then(
            literal("finishmap")
                .summary("Finish a chess map.")
                .then(player().then(map.runs(finish_map as WorldExec))),
        )
        .then(
            literal("clearmap")
                .summary("Clear every finished chess map.")
                .then(player().runs(clear_maps as WorldExec)),
        )
        .then(
            literal("level")
                .summary("Set the chess level.")
                .then(player().then(arg("level", number()).runs(set_chess_level as WorldExec))),
        )
}

fn expedition() -> WorldCommand {
    let path = || arg("path", ArgType::lookup(LookupKey::ExpeditionPath));
    let avatars = ArgType::repeat(ArgType::lookup(LookupKey::Avatar), 1);

    command("expedition", "command.expedition")
        .summary("Start, recall or take the reward of a player's expedition path.")
        .target(TargetRule::Online)
        .then(
            literal("start")
                .summary("Send avatars on a path, as the 7.2 client no longer can.")
                .then(
                    player()
                        .then(path().then(arg("avatars", avatars).runs(start_path as WorldExec))),
                ),
        )
        .then(
            literal("recall")
                .summary("Recall the avatars of a path.")
                .then(player().then(path().runs(recall_path as WorldExec))),
        )
        .then(
            literal("reward")
                .summary("Take the reward of a finished path.")
                .then(player().then(path().runs(take_path_reward as WorldExec))),
        )
}

fn fungus() -> WorldCommand {
    let cultivation = arg("cultivation", ArgType::lookup(LookupKey::FungusCultivate));

    command("fungus", "command.fungus")
        .summary("Capture or cultivate a fungus of a player's fungus fighter activity.")
        .target(TargetRule::Online)
        .then(
            literal("capture")
                .summary("Capture a fungus.")
                .then(player().then(
                    arg("fungus", ArgType::lookup(LookupKey::Fungus)).runs(capture as WorldExec),
                )),
        )
        .then(
            literal("cultivate")
                .summary("Run a fungus cultivation at a step.")
                .then(
                    player()
                        .then(cultivation.then(arg("step", number()).runs(cultivate as WorldExec))),
                ),
        )
}

fn irodori() -> WorldCommand {
    let theme = arg("theme", ArgType::lookup(LookupKey::IrodoriTheme));

    command("irodori", "command.irodori")
        .summary("Finish a flower theme of a player's Irodori activity.")
        .target(TargetRule::Online)
        .then(
            literal("flowerfinish")
                .summary("Finish a flower theme.")
                .then(player().then(theme.runs(finish_flower_theme as WorldExec))),
        )
}

fn ranked_match() -> WorldCommand {
    let gallery = arg("gallery", ArgType::lookup(LookupKey::RankedGallery));

    command("rankedmatch", "command.rankedmatch")
        .summary("Win the ranked match level of a gallery for a player, with a score.")
        .target(TargetRule::Online)
        .then(
            literal("finish")
                .summary("Win the level with a score.")
                .then(player().then(
                    gallery.then(arg("score", number()).runs(finish_ranked_match as WorldExec)),
                )),
        )
}

fn add_score(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id("activity")?;
    let activity = ActivityId(id);
    let added = add_score_by_gm(world, player, activity, args.u32("amount")?)
        .map_err(|retcode| refused(format_args!("add score to activity {id}"), retcode))?;

    let record = world
        .get::<Activities>(player)
        .and_then(|all| all.get(activity));
    let (score, limit) = record.map_or((0, 0), |record| (record.score, record.score_limit));

    Ok(score_raised(id, added, score, limit))
}

fn score_raised(id: u32, added: u32, score: u32, limit: u32) -> Reply {
    let limit = thousands(limit.into());
    if added == 0 {
        return Reply::info(text!(
            "The score of activity {id:value} is already at its limit of {limit:value}, so \
             nothing changed.",
            id,
            limit
        ));
    }

    Reply::success(text!(
        "Raised the score of activity {id:value} by {added:value} to {score:value} of \
         {limit:value}.",
        id,
        added = thousands(added.into()),
        score = thousands(score.into()),
        limit
    ))
}

fn set_score_limit(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id("activity")?;
    let limit = args.u32("limit")?;
    set_score_limit_by_gm(world, player, ActivityId(id), limit).map_err(|retcode| {
        refused(
            format_args!("set the score limit of activity {id}"),
            retcode,
        )
    })?;

    Ok(Reply::success(text!(
        "Set the score limit of activity {id:value} to {limit:value}.",
        id,
        limit = thousands(limit.into())
    )))
}

fn finish_map(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let map = args.id("map")?;
    finish_map_by_gm(world, player, map)
        .map_err(|retcode| refused(format_args!("finish chess map {map}"), retcode))?;

    Ok(Reply::success(text!(
        "Finished chess map {map:value}.",
        map
    )))
}

fn clear_maps(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    clear_finished_maps_by_gm(world, player)
        .map_err(|retcode| refused("clear the finished chess maps", retcode))?;

    Ok(Reply::success("Cleared every finished chess map."))
}

fn set_chess_level(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let level = args.u32("level")?;
    set_level_by_gm(world, player, level)
        .map_err(|retcode| refused(format_args!("set the chess level to {level}"), retcode))?;

    Ok(Reply::success(text!(
        "Set the chess level to {level:value}.",
        level
    )))
}

fn start_path(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let path_id = args.id("path")?;
    let avatar_ids: Vec<AvatarId> = args.ids("avatars")?.into_iter().map(AvatarId).collect();
    let count = i64::try_from(avatar_ids.len()).unwrap_or(i64::MAX);
    let sent = Text::from("Sent ").counted(count, "avatar", "avatars");
    let start = PathStart { path_id, avatar_ids, ..PathStart::default() };

    path::start(world, player, &start)
        .map_err(|retcode| refused(format_args!("start expedition path {path_id}"), retcode))?;

    Ok(Reply::success(sent.append(text!(
        " on expedition path {path_id:value}.",
        path_id
    ))))
}

fn recall_path(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let path_id = args.id("path")?;
    path::recall(world, player, path_id)
        .map_err(|retcode| refused(format_args!("recall expedition path {path_id}"), retcode))?;

    Ok(Reply::success(text!(
        "Recalled the avatars of expedition path {path_id:value}.",
        path_id
    )))
}

fn take_path_reward(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let path_id = args.id("path")?;
    let level = path::take_reward(world, player, path_id).map_err(|retcode| {
        refused(
            format_args!("take the reward of expedition path {path_id}"),
            retcode,
        )
    })?;

    Ok(Reply::success(text!(
        "Took the reward of expedition path {path_id:value} at level {level:value}.",
        path_id,
        level
    )))
}

fn capture(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let fungus = args.id("fungus")?;
    capture_by_gm(world, player, fungus)
        .map_err(|retcode| refused(format_args!("capture fungus {fungus}"), retcode))?;

    Ok(Reply::success(text!(
        "Captured fungus {fungus:value}.",
        fungus
    )))
}

fn cultivate(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let cultivation = args.id("cultivation")?;
    let step = args.u32("step")?;
    cultivate_by_gm(world, player, cultivation, step).map_err(|retcode| {
        refused(
            format_args!("run fungus cultivation {cultivation} at step {step}"),
            retcode,
        )
    })?;

    Ok(Reply::success(text!(
        "Ran fungus cultivation {cultivation:value} at step {step:value}.",
        cultivation,
        step
    )))
}

fn finish_flower_theme(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let theme = args.id("theme")?;
    finish_flower_theme_by_gm(world, player, theme)
        .map_err(|retcode| refused(format_args!("finish flower theme {theme}"), retcode))?;

    Ok(Reply::success(text!(
        "Finished flower theme {theme:value}.",
        theme
    )))
}

/// Reports a won level of the ranked match play naming the gallery, as its settle would.
fn finish_ranked_match(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let gallery = args.id("gallery")?;
    let score = args.u32("score")?;
    let data = world.resource::<GameData>().0.clone();
    let level = data.activity().ranked_match.level_of_gallery(gallery);
    let (_, level) = level.ok_or_else(|| {
        Failure::not_found(format!(
            "No ranked match level plays gallery {gallery}. Name the gallery of a ranked match \
             level."
        ))
    })?;

    ranked_match_settled(world, player, gallery, true, score, 0);

    Ok(Reply::success(text!(
        "Won the ranked match level {level:value} of gallery {gallery:value} with a score of \
         {score:value}.",
        level,
        gallery,
        score = thousands(score.into())
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        Caller, Candidate, CommandRegistry, Context, HelpLayout, LineOutcome, Lookup, LookupCx,
        OnlinePlayer, Players, Resolved, TargetSource, render,
    };
    use open_shen_types::{PermissionSet, Uid};

    use super::*;

    /// Any decimal id of any table.
    struct Ids;

    impl Lookup for Ids {
        fn resolve(&self, _: LookupKey, word: &str, _: &LookupCx<'_>) -> Resolved {
            match word.parse() {
                Ok(id) => Resolved::One(id),
                Err(_) => Resolved::None { closest: Vec::new() },
            }
        }

        fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
            Vec::new()
        }
    }

    /// Nobody online, so only `@` forms name a player.
    struct Nobody;

    impl Players for Nobody {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            Vec::new()
        }

        fn known(&self, _: Uid) -> bool {
            false
        }
    }

    /// The line's canonical form with its target, or the first line of the reply refusing it.
    fn canonical(line: &str) -> Result<String, String> {
        let trees = CommandRegistry::new(all()).expect("the commands build");
        let held = PermissionSet::all();
        let cx = Context {
            caller: Caller::Player(Uid(100_000_001)),
            permissions: &held,
            target: TargetSource::None,
            lookup: &Ids,
            players: &Nobody,
            help: HelpLayout::Unpaged,
            locale: Default::default(),
        };

        let reply = match trees.run_line(line, &cx) {
            LineOutcome::Run(run) => return Ok(run.parsed.canonical_line_with_target(run.command)),
            LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => reply,
            LineOutcome::Denied(denied) => denied.reply(),
            LineOutcome::SetTarget(_) => panic!("{line} named the target builtin"),
        };

        Err(render::plain(&reply).remove(0))
    }

    #[test]
    fn each_command_takes_its_subcommand_then_the_target_then_its_values() {
        let lines = [
            ("activity score @s 2027 500", "activity score @s 2027 500"),
            (
                "ACTIVITY SetScoreLimit @100000002 5111 6000",
                "activity setscorelimit @100000002 5111 6000",
            ),
            ("chess finishmap @s 9999", "chess finishmap @s 9999"),
            ("chess CLEARMAP @s", "chess clearmap @s"),
            ("chess level @s 3", "chess level @s 3"),
            (
                "expedition start @s 11 10000002 10000007",
                "expedition start @s 11 10000002 10000007",
            ),
            ("expedition Recall @s 11", "expedition recall @s 11"),
            ("expedition reward @s 3", "expedition reward @s 3"),
            ("fungus capture @s 4", "fungus capture @s 4"),
            ("fungus CULTIVATE @s 10 3", "fungus cultivate @s 10 3"),
            ("irodori flowerfinish @s 3", "irodori flowerfinish @s 3"),
            (
                "rankedmatch FINISH @s 90402 4000",
                "rankedmatch finish @s 90402 4000",
            ),
        ];

        for (line, expected) in lines {
            assert_eq!(canonical(line).as_deref(), Ok(expected), "{line}");
        }
    }

    #[test]
    fn the_retired_forms_and_lines_missing_a_value_are_refused() {
        let lines = [
            (
                "activity score 2027 500",
                "Error: No known player has the uid 2027. Write @2027 to target it anyway.",
            ),
            (
                "activity @s score 2027 500",
                "Error: Expected score or setscorelimit, but got \"@s\".",
            ),
            (
                "activity score @s 2027 0",
                "Error: The amount must be from 1 to 4,294,967,295, but got 0.",
            ),
            (
                "activity setscorelimit @s 5111 -1",
                "Error: The limit must be from 0 to 4,294,967,295, but got -1.",
            ),
            (
                "chess clearmap",
                "Error: This command needs a target. Type @s, a uid or a nickname, or remember \
                 one with target.",
            ),
            (
                "chess level @s 1 2",
                "Error: The command ends before \"2\".",
            ),
            (
                "expedition start @s 11",
                "Error: Expected <avatars> at the end of the line.",
            ),
            (
                "fungus capture 4",
                "Error: No known player has the uid 4. Write @4 to target it anyway.",
            ),
            (
                "fungus cultivate @s 10",
                "Error: Expected <step> at the end of the line.",
            ),
            (
                "irodori flowerfinish @s",
                "Error: Expected <theme> at the end of the line.",
            ),
            (
                "rankedmatch finish @s 90402",
                "Error: Expected <score> at the end of the line.",
            ),
        ];

        for (line, expected) in lines {
            assert_eq!(canonical(line).unwrap_err(), expected, "{line}");
        }
    }

    #[test]
    fn a_refusal_names_the_action_and_the_retcode() {
        let named = refused("finish chess map 1", Retcode::FAIL).text.to_plain();
        let unnamed = refused(format_args!("capture fungus {}", 4), Retcode(-77))
            .text
            .to_plain();

        assert_eq!(
            named,
            "The game refused to finish chess map 1 (retcode -1, RET_FAIL)."
        );
        assert_eq!(
            unnamed,
            "The game refused to capture fungus 4 (retcode -77)."
        );
    }

    #[test]
    fn a_raised_score_styles_its_numbers_as_values_and_reads_as_before() {
        let raised = score_raised(5003, 1_200, 2_400, 10_000);
        let capped = score_raised(5003, 0, 10_000, 10_000);

        assert_eq!(
            render::plain(&raised),
            ["Raised the score of activity 5003 by 1,200 to 2,400 of 10,000."]
        );
        assert_eq!(
            render::plain(&capped),
            ["The score of activity 5003 is already at its limit of 10,000, so nothing changed."]
        );
        assert_eq!(
            raised.lines[0],
            Text::new()
                .plain("Raised the score of activity ")
                .value(5003)
                .plain(" by ")
                .value("1,200")
                .plain(" to ")
                .value("2,400")
                .plain(" of ")
                .value("10,000")
                .plain(".")
        );
    }
}
