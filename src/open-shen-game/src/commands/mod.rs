//! Admin commands: specs, the registry, the shared line path and the stock commands.

pub mod args;
pub mod combat;
#[cfg(feature = "feature-exploration")]
mod fishing;
#[cfg(feature = "feature-gcg")]
mod gcg;
mod give;
pub(crate) mod handle;
pub mod handler;
#[cfg(feature = "feature-home")]
mod home;
mod hooks;
pub mod lookup;
mod permission;
#[cfg(feature = "world-play")]
mod play;
mod player_ops;
mod quest;
pub mod registry;
pub mod remote;
mod scene;
mod server;
mod spawn;
#[cfg(test)]
pub(crate) mod testing;
mod time;
#[cfg(feature = "feature-widget")]
mod widget;
pub(crate) mod world;

use std::sync::Arc;

use open_shen_commands::CommandDef;

use open_shen_ecs::prelude::{
    Entity, GameData, ObjectGuid, PlayerUid, Recipient, Resource, WallClock, World, emit, send,
};
#[cfg(feature = "feature-activity")]
use open_shen_feature_activity::{ActivityDungeon, DungeonStart};
use open_shen_player_core::avatar::{
    AddNotify, AvatarCore, ObtainOutcome, by_id, count, obtain, set_level_by_gm,
    unlock_constellations,
};
use open_shen_player_core::basic::ChatBlock;
use open_shen_player_core::basic::daily::force_refresh;
use open_shen_player_core::basic::open_state::{self, OpenStateId};
use open_shen_player_core::scene_progress::relock_points;
use open_shen_player_quest::daily::{claim_by_gm, reset_vars_by_gm, set_by_gm};
use open_shen_player_quest::exec::state::{ABYSS_WAR_STARTED, AbyssWarMap, set_abyss_war_state};
use open_shen_player_quest::gate::report::{QuestReport, render_json, render_text, report_live};
use open_shen_player_quest::talk::on_talk;
use open_shen_proto::game::{ActionReasonType, ClientReconnectNotify};
use open_shen_resources::{Lang, NameKind, ResourcePack};
use open_shen_transport::admin::{AdminOp, admin_op};
use open_shen_types::{AvatarId, EntityId, Guid, MainQuestId, PointId, SceneId, TalkId};
#[cfg(feature = "feature-activity")]
use open_shen_types::{DungeonId, Retcode};
use open_shen_world_ability::PlayerTrainCalled;
use open_shen_world_gadget::on_weather_change;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::weather::forecast::force_forecast;
use open_shen_world_scene::weather::{ClimateType, force_climate};
use open_shen_world_scene::world::time::{MINUTES_PER_DAY, set_game_time_by_gm};

pub use handle::ConsoleHandle;
pub use open_shen_command_dispatch::{AccountCall, Executed, TargetChange};
pub use registry::{CommandError, CommandRegistry};
pub(crate) use spawn::{MONSTER_LEVEL, SPAWN_AHEAD_M, SPAWN_COUNT};

use args::{ArgError, ArgReader, Names};
use handler::Handler;

use crate::coop::availability::{normal_quest_block, unlock_quest_block};
use crate::runtime::RuntimeEnv;

pub struct CommandSpec {
    /// `[a-z0-9_-]`, unique across every name and alias.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    /// `"give <item_id> [count]"`
    pub usage: &'static str,
    pub summary: &'static str,
    /// A `PermissionNode` checked when the registry is built, `None` only for a builtin.
    pub node: Option<&'static str>,
    pub target: TargetRule,
    pub kind: SpecKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRule {
    /// Server-wide: list, announce.
    None,
    /// Any existing player, with offline targets going through the offline queue.
    Player,
    /// The target must be online somewhere in the region.
    Online,
}

pub enum SpecKind {
    /// A builder command: args travel raw as `AdminOp::Custom` and run on the target's world.
    Custom(CustomExec),
    /// Runs on the game process that read the line, with no target: quest-report.
    Local { check: LocalCheck, exec: LocalExec },
    /// Answered by the frontend itself.
    Builtin(Builtin),
}

pub type CustomExec = fn(&mut World, Entity, &[String]) -> Result<Vec<String>, String>;

/// Runs in `run_line`, so a bad line answers with its usage and leaves no audit row.
pub type LocalCheck = fn(&mut ArgReader<'_>) -> Result<(), ArgError>;

pub type LocalExec = fn(&RuntimeEnv, &[String]) -> Result<Vec<String>, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Help,
    Target,
}

/// The registry in every world, for the executor's custom commands.
#[derive(Resource, Clone)]
pub struct Commands(pub Arc<CommandRegistry>);

/// The language of the op the world runs now, set by the admin executor before each op.
#[derive(Resource, Clone, Copy)]
pub struct CallerLang(pub Lang);

/// The game's own commands on the tree, in name order.
///
/// Plugins register theirs.
pub fn stock_commands() -> Vec<CommandDef<Handler>> {
    vec![
        server::announce(),
        #[cfg(feature = "feature-exploration")]
        fishing::fishing(),
        #[cfg(feature = "feature-gcg")]
        gcg::gcg(),
        give::give(),
        player_ops::godmode(),
        player_ops::heal(),
        #[cfg(feature = "feature-home")]
        home::home(),
        player_ops::kick(),
        server::list(),
        give::mail(),
        #[cfg(feature = "world-play")]
        play::mpplay(),
        permission::permission(),
        player_ops::prop(),
        quest::quest(),
        give::recharge(),
        #[cfg(feature = "world-play")]
        play::sceneplay(),
        spawn::spawn(),
        time::time(),
        player_ops::tp(),
        player_ops::unlockmap(),
        #[cfg(feature = "feature-widget")]
        widget::widget(),
    ]
}

/// A stock op as a typed command's builder hands it to the router.
fn stock_op(op: admin_op::Op) -> AdminOp {
    AdminOp { op: Some(op), ..AdminOp::default() }
}

pub fn stock() -> Vec<CommandSpec> {
    #[cfg_attr(
        not(any(
            feature = "feature-activity",
            feature = "feature-gacha",
            feature = "feature-role-combat"
        )),
        expect(unused_mut)
    )]
    let mut specs = vec![
        CommandSpec {
            name: "help",
            aliases: &["?"],
            usage: "help [command]",
            summary: "list the commands you may run",
            node: None,
            target: TargetRule::None,
            kind: SpecKind::Builtin(Builtin::Help),
        },
        CommandSpec {
            name: "target",
            aliases: &["t"],
            usage: "target <player> | target off",
            summary: "aim later commands at a player",
            node: None,
            target: TargetRule::None,
            kind: SpecKind::Builtin(Builtin::Target),
        },
        CommandSpec {
            name: "lockpoint",
            aliases: &[],
            usage: LOCKPOINT_USAGE,
            summary: "lock scene points again, as before an unlock, until a quest opens them",
            node: Some("command.lockpoint"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(lock_point),
        },
        CommandSpec {
            name: "quest-report",
            aliases: &["questreport"],
            usage: "quest-report --live [--json] [--main <id>]",
            summary: "list the main quests the gate blocks, with this game's failed execs",
            node: Some("command.questreport"),
            target: TargetRule::None,
            kind: SpecKind::Local { check: check_report_args, exec: quest_report_line },
        },
        CommandSpec {
            name: "questblock",
            aliases: &[],
            usage: QUEST_BLOCK_USAGE,
            summary: "let the player into co-op past its co-op blocking quests, or restore the block",
            node: Some("command.questblock"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(quest_block),
        },
        CommandSpec {
            name: "talk",
            aliases: &[],
            usage: TALK_USAGE,
            summary: "finish a talk as the client's talk request does: its execs, then its quests",
            node: Some("command.talk"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(talk),
        },
        CommandSpec {
            name: "killall",
            aliases: &["kill_all_monster"],
            usage: "killall [all|group_id] [force]",
            summary: "kill the monsters in sight, or in the scene or one group; force past limbo",
            node: Some("command.killall"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(combat::kill_all),
        },
        CommandSpec {
            name: "mpblock",
            aliases: &[],
            usage: crate::coop::MP_BLOCK_USAGE,
            summary: "block the player from co-op for some seconds, kicking its guests; 0 lifts it",
            node: Some("command.mpblock"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(crate::coop::mp_block),
        },
        CommandSpec {
            name: "energy",
            aliases: &[],
            usage: "energy",
            summary: "fill the field team's elemental burst energy",
            node: Some("command.energy"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(combat::energy),
        },
        CommandSpec {
            name: "hp",
            aliases: &[],
            usage: "hp <percent>",
            summary: "set the living field team's HP to a percent of its max",
            node: Some("command.hp"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(combat::hp),
        },
        CommandSpec {
            name: "kill",
            aliases: &[],
            usage: "kill self|<entity_id>|config <config_id>|gadget <gadget_id>",
            summary: "let the field team fall as if a monster killed it, or kill one monster or gadget",
            node: Some("command.kill"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(combat::kill_creature),
        },
        CommandSpec {
            name: "serverbuff",
            aliases: &[],
            usage: "serverbuff add|del <buff_id>",
            summary: "add a server buff to the current avatar or its team, or remove one",
            node: Some("command.serverbuff"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(combat::server_buff),
        },
        CommandSpec {
            name: "clock",
            aliases: &[],
            usage: CLOCK_USAGE,
            summary: "move the player's in-world clock forward to a time of day",
            node: Some("command.clock"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(clock),
        },
        CommandSpec {
            name: "suite",
            aliases: &[],
            usage: scene::SUITE_USAGE,
            summary: "add a suite to a group loaded in the player's scene",
            node: Some("command.suite"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::suite),
        },
        CommandSpec {
            name: "dynamicgroup",
            aliases: &[],
            usage: scene::DYNAMIC_GROUP_USAGE,
            summary: "register a dynamic_load group of the player's scene so it loads by distance",
            node: Some("command.dynamicgroup"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::dynamic_group),
        },
        CommandSpec {
            name: "group",
            aliases: &[],
            usage: scene::GROUP_USAGE,
            summary: "raise a Lua event on, or retag a chest in, a group in the player's scene",
            node: Some("command.group"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::group),
        },
        CommandSpec {
            name: "worktop",
            aliases: &[],
            usage: scene::WORKTOP_USAGE,
            summary: "select a worktop option as the player's client would, triggers included",
            node: Some("command.worktop"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::worktop),
        },
        CommandSpec {
            name: "leveltag",
            aliases: &[],
            usage: scene::LEVEL_TAG_USAGE,
            summary: "change to a level tag in the player's own world",
            node: Some("command.leveltag"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::level_tag),
        },
        CommandSpec {
            name: "dungeon",
            aliases: &[],
            usage: scene::DUNGEON_USAGE,
            summary: "enter a dungeon by id from where the player stands",
            node: Some("command.dungeon"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::dungeon),
        },
        CommandSpec {
            name: "dungeonteam",
            aliases: &[],
            usage: scene::DUNGEON_TEAM_USAGE,
            summary: "form the host's ready co-op team of every world player for a dungeon",
            node: Some("command.dungeonteam"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::dungeon_team),
        },
        CommandSpec {
            name: "randtask",
            aliases: &[],
            usage: scene::RAND_TASK_USAGE,
            summary: "spawn a random task at the nearest point of the player's zone",
            node: Some("command.randtask"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(scene::rand_task),
        },
        CommandSpec {
            name: "dailytask",
            aliases: &[],
            usage: DAILYTASK_USAGE,
            summary: "replace the player's commissions, claim the score reward or zero task vars",
            node: Some("command.dailytask"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(daily_task),
        },
        CommandSpec {
            name: "daily",
            aliases: &[],
            usage: DAILY_USAGE,
            summary: "run the player's daily reset now, even before a saved reset on a later day",
            node: Some("command.daily"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(daily),
        },
        CommandSpec {
            name: "openstate",
            aliases: &[],
            usage: "openstate <id> [value] | openstate all | openstate reset",
            summary: "set an open state, open every one, or reset to what a fresh login opens",
            node: Some("command.openstate"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(open_state),
        },
        CommandSpec {
            name: "relog",
            aliases: &["reconnect"],
            usage: "relog",
            summary: "send the player back to the login screen to log in again",
            node: Some("command.relog"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(relog),
        },
        CommandSpec {
            name: "chatban",
            aliases: &[],
            usage: CHATBAN_USAGE,
            summary: "keep the player from world and private chat for a time, or lift it",
            node: Some("command.chatban"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(chat_ban),
        },
        CommandSpec {
            name: "avatar",
            aliases: &[],
            usage: AVATAR_USAGE,
            summary: "give the player an avatar, or set an owned avatar's level",
            node: Some("command.avatar"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(avatar),
        },
        CommandSpec {
            name: "talent",
            aliases: &[],
            usage: TALENT_USAGE,
            summary: "unlock an owned avatar's constellations up to a count, free",
            node: Some("command.talent"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(talent),
        },
        CommandSpec {
            name: "team",
            aliases: &[],
            usage: TEAM_USAGE,
            summary: "replace the player's field team, the first avatar leading",
            node: Some("command.team"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(team),
        },
        CommandSpec {
            name: "weather",
            aliases: &[],
            usage: WEATHER_USAGE,
            summary: "force the climate of the player's weather area, or clear it",
            node: Some("command.weather"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(weather),
        },
        CommandSpec {
            name: "train",
            aliases: &[],
            usage: TRAIN_USAGE,
            summary: "call the player's Snezhnaya train where they stand",
            node: Some("command.train"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(train),
        },
        CommandSpec {
            name: "abysswar",
            aliases: &[],
            usage: ABYSSWAR_USAGE,
            summary: "start an Abyss war level or limit region for the player",
            node: Some("command.abysswar"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(abyss_war),
        },
    ];
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "actdungeon",
        aliases: &[],
        usage: ACTDUNGEON_USAGE,
        summary: "start an effigy, effigy challenge V2, channeller slab, char amusement, chess, Irodori chess or fungus fighter dungeon",
        node: Some("command.actdungeon"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(act_dungeon),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "fungus",
        aliases: &[],
        usage: FUNGUS_USAGE,
        summary: "capture or cultivate a fungus of the opening fungus fighter activity",
        node: Some("command.fungus"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(fungus),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "expedition",
        aliases: &[],
        usage: EXPEDITION_USAGE,
        summary: "start, recall or take the reward of a path of the opening expedition activity",
        node: Some("command.expedition"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(expedition),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "irodori",
        aliases: &[],
        usage: IRODORI_USAGE,
        summary: "finish a flower theme of the opening Irodori activity",
        node: Some("command.irodori"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(irodori),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "activity",
        aliases: &[],
        usage: ACTIVITY_USAGE,
        summary: "add score to an opening activity, or set its score limit",
        node: Some("command.activity"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(activity),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "chess",
        aliases: &[],
        usage: CHESS_USAGE,
        summary: "finish or clear chess maps, or set the chess level, of the opening chess activity",
        node: Some("command.chess"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(chess),
    });
    #[cfg(feature = "feature-gacha")]
    specs.push(CommandSpec {
        name: "gacha",
        aliases: &[],
        usage: GACHA_USAGE,
        summary: "read the pack's gacha tables again and swap them into every world on this game",
        node: Some("command.gacha"),
        target: TargetRule::None,
        kind: SpecKind::Local { check: check_gacha_args, exec: gacha_line },
    });
    #[cfg(feature = "feature-role-combat")]
    specs.push(CommandSpec {
        name: "rolecombat",
        aliases: &[],
        usage: ROLECOMBAT_USAGE,
        summary: "win the Imaginarium Theater act the player stands in, or clear the run",
        node: Some("command.rolecombat"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(role_combat),
    });
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    specs.push(CommandSpec {
        name: "hideandseek",
        aliases: &[],
        usage: HIDEANDSEEK_USAGE,
        summary: "start a hide and seek play on a map, or end its stage or the play",
        node: Some("command.hideandseek"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(hide_and_seek),
    });
    #[cfg(feature = "feature-activity")]
    specs.push(CommandSpec {
        name: "rankedmatch",
        aliases: &[],
        usage: RANKEDMATCH_USAGE,
        summary: "win the ranked match level of a gallery with a score",
        node: Some("command.rankedmatch"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(ranked_match),
    });
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    specs.push(CommandSpec {
        name: "fungustrain",
        aliases: &[],
        usage: crate::seam::activity::fungus_training::TRAINING_USAGE,
        summary: "pick, back up or clear a fungus training run, as the requests would",
        node: Some("command.fungustrain"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(crate::seam::activity::fungus_training::console),
    });
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    specs.push(CommandSpec {
        name: "vintage",
        aliases: &[],
        usage: crate::seam::activity::vintage::VINTAGE_USAGE,
        summary: "decorate a Vintage market booth or start a hunting stage, as the requests would",
        node: Some("command.vintage"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(crate::seam::activity::vintage::console),
    });
    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    specs.push(CommandSpec {
        name: "wintercamp",
        aliases: &[],
        usage: crate::seam::activity::winter_camp::WINTERCAMP_USAGE,
        summary: "edit a winter camp snowman, as the request would",
        node: Some("command.wintercamp"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(crate::seam::activity::winter_camp::console),
    });

    specs
}

/// `all` opens what the early quests would, so the rest of the game is reachable without them.
fn open_state(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || "usage: openstate <id> [value] | openstate all | openstate reset".to_owned();
    if let [all] = args
        && all == "all"
    {
        let data = world.resource::<GameData>().0.clone();
        let rows = &data.avatar().open_states;
        let states = rows.iter().map(|row| (OpenStateId(row.id), 1));
        open_state::set_many(world, player, states);

        return Ok(vec![format!("opened {} open states", rows.len())]);
    }

    if let [reset] = args
        && reset == "reset"
    {
        let open = open_state::reset(world, player);
        return Ok(vec![format!("reset open states, {open} open")]);
    }

    let (id, value) = match args {
        [id] => (id.as_str(), "1"),
        [id, value] => (id.as_str(), value.as_str()),
        _ => return Err(usage()),
    };

    let id = id.parse().map_err(|_| usage())?;
    let value = value.parse().map_err(|_| usage())?;
    open_state::set(world, player, OpenStateId(id), value);

    Ok(vec![format!("set open state {id} to {value}")])
}

/// Makes the client log out and back in by itself.
fn relog(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    if !args.is_empty() {
        return Err("usage: relog".to_owned());
    }

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    send(
        world,
        Recipient::Player(uid),
        ClientReconnectNotify::default(),
    );

    Ok(vec![format!("sent {uid} back to log in")])
}

const CHATBAN_USAGE: &str = "chatban <seconds> | chatban off";

/// Blocks the player's chat for `secs` seconds, or lifts the block with `off`.
fn chat_ban(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || format!("usage: {CHATBAN_USAGE}");
    let [arg] = args else {
        return Err(usage());
    };

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    if arg.eq_ignore_ascii_case("off") {
        world.entity_mut(player).insert(ChatBlock::default());
        return Ok(vec![format!("lifted the chat ban of {uid}")]);
    }

    let secs: u32 = arg
        .parse()
        .ok()
        .filter(|secs| *secs > 0)
        .ok_or_else(usage)?;
    let now = world.resource::<WallClock>().now().as_secs();
    let end_secs = u32::try_from(now).unwrap_or(u32::MAX).saturating_add(secs);
    world.entity_mut(player).insert(ChatBlock { end_secs });

    Ok(vec![format!("banned {uid} from chat until {end_secs}")])
}

const QUEST_BLOCK_USAGE: &str = "questblock unlock|normal";

/// Lets co-op past the player's blocking quests, or restores the block.
///
/// The unlock lasts until `normal` or a relog.
fn quest_block(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || format!("usage: {QUEST_BLOCK_USAGE}");
    let [mode] = args else {
        return Err(usage());
    };

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    if mode.eq_ignore_ascii_case("unlock") {
        unlock_quest_block(world, player);
        return Ok(vec![format!(
            "co-op of {uid} now ignores its blocking quests"
        )]);
    }

    if mode.eq_ignore_ascii_case("normal") {
        normal_quest_block(world, player);
        return Ok(vec![format!(
            "co-op of {uid} honours its blocking quests again"
        )]);
    }

    Err(usage())
}

pub(crate) const TALK_USAGE: &str = "talk finish <talk_id>";

/// `NpcTalkReq`'s `on_talk` with no NPC, so a talk setting its gadget's state fails.
pub(crate) fn talk(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let usage = || format!("usage: {TALK_USAGE}");
    let [finish, talk] = args else {
        return Err(usage());
    };

    if !finish.eq_ignore_ascii_case("finish") {
        return Err(usage());
    }

    let talk = talk.parse().map(TalkId).map_err(|_| usage())?;

    let data = world.resource::<GameData>().0.clone();
    if !data.quest().talk.talks.contains(talk) {
        return Err(format!("no talk {talk}"));
    }

    on_talk(world, player, EntityId::from_raw(0), talk)
        .map_err(|_| format!("talk {talk} stopped at a failing finish exec"))?;

    Ok(vec![format!("finished talk {talk}")])
}

const TRAIN_USAGE: &str = "train call";

/// The 7.2 call trigger gadget's `CallPlayerSnezhnayaTrain`, for a player with no gadget near.
fn train(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let [call] = args else {
        return Err(format!("usage: {TRAIN_USAGE}"));
    };

    if !call.eq_ignore_ascii_case("call") {
        return Err(format!("usage: {TRAIN_USAGE}"));
    }

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    emit(world, PlayerTrainCalled { uid, state: None });

    Ok(vec![format!("called the train of {uid}")])
}

const ABYSSWAR_USAGE: &str = "abysswar start <level|region> <id>";

/// Starts the Abyss war as its start requests do, with none of their checks.
fn abyss_war(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let (map, id) = abyss_war_arg(args)?;

    set_abyss_war_state(world, player, map, &[id], ABYSS_WAR_STARTED);

    Ok(vec![format!("started Abyss war {map:?} {id}")])
}

fn abyss_war_arg(args: &[String]) -> Result<(AbyssWarMap, u32), String> {
    let usage = || format!("usage: {ABYSSWAR_USAGE}");
    let [start, map, id] = args else {
        return Err(usage());
    };

    if !start.eq_ignore_ascii_case("start") {
        return Err(usage());
    }

    let map = if map.eq_ignore_ascii_case("level") {
        AbyssWarMap::Level
    } else if map.eq_ignore_ascii_case("region") {
        AbyssWarMap::LimitRegion
    } else {
        return Err(usage());
    };

    let id = id.parse().map_err(|_| usage())?;

    Ok((map, id))
}

const DAILYTASK_USAGE: &str =
    "dailytask set <daily_task_id...> | dailytask claim | dailytask resetvar [daily_task_id]";

#[derive(Debug, PartialEq, Eq)]
enum DailyTaskAction {
    Set(Vec<u32>),
    Claim,
    ResetVar(Option<u32>),
}

/// Replaces the daily tasks, claims Katheryne's score reward or resets the task vars.
fn daily_task(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let action = daily_task_arg(args)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    match action {
        DailyTaskAction::Set(ids) => {
            set_by_gm(world, player, &ids).map_err(|error| error.to_string())?;

            let ids: Vec<String> = ids.iter().map(u32::to_string).collect();
            Ok(vec![format!(
                "set the daily tasks of {uid} to {}",
                ids.join(", ")
            )])
        }
        DailyTaskAction::Claim => {
            let items = claim_by_gm(world, player)
                .map_err(|retcode| format!("the score reward of {uid} was refused: {retcode:?}"))?;

            Ok(vec![format!(
                "claimed the daily score reward of {uid}: {} item lines",
                items.len()
            )])
        }
        DailyTaskAction::ResetVar(task) => {
            let held = reset_vars_by_gm(world, player, task)
                .map_err(|retcode| format!("the var reset of {uid} was refused: {retcode:?}"))?;

            let scope = task.map(|task| format!(" for {task}")).unwrap_or_default();
            let done = if held { "reset the" } else { "no" };
            Ok(vec![format!("{done} daily task vars of {uid}{scope}")])
        }
    }
}

fn daily_task_arg(args: &[String]) -> Result<DailyTaskAction, String> {
    let usage = || format!("usage: {DAILYTASK_USAGE}");
    let Some((action, ids)) = args.split_first() else {
        return Err(usage());
    };

    if action.eq_ignore_ascii_case("claim") && ids.is_empty() {
        return Ok(DailyTaskAction::Claim);
    }

    if action.eq_ignore_ascii_case("resetvar") {
        return match ids {
            [] => Ok(DailyTaskAction::ResetVar(None)),
            [id] => id
                .parse()
                .map(|id| DailyTaskAction::ResetVar(Some(id)))
                .map_err(|_| usage()),
            _ => Err(usage()),
        };
    }

    if !action.eq_ignore_ascii_case("set") || ids.is_empty() {
        return Err(usage());
    }

    let ids = ids.iter().map(|id| id.parse().map_err(|_| usage()));

    ids.collect::<Result<_, _>>().map(DailyTaskAction::Set)
}

const DAILY_USAGE: &str = "daily refresh";

/// For a save whose reset a `time shift` then `time reset` left on a later day.
fn daily(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    daily_arg(args)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    let held = force_refresh(world, player).ok_or("no daily reset here")?;

    Ok(vec![format!(
        "refreshed the day of {uid}; its saved reset was at {} ms",
        held.0
    )])
}

fn daily_arg(args: &[String]) -> Result<(), String> {
    match args {
        [action] if action.eq_ignore_ascii_case("refresh") => Ok(()),
        _ => Err(format!("usage: {DAILY_USAGE}")),
    }
}

const CLOCK_USAGE: &str = "clock <hour>[:<minute>]";
const MINUTES_PER_HOUR: u32 = 60;

/// Moves the game clock forward to the next such minute of the day, even when locked.
fn clock(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let minute_of_day = clock_minute(args)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;

    let minutes = set_game_time_by_gm(world, player, minute_of_day)
        .map_err(|error| format!("game time of {uid} not set: {error}"))?;
    let day = minutes / u64::from(MINUTES_PER_DAY);
    let (hour, minute) = (
        minute_of_day / MINUTES_PER_HOUR,
        minute_of_day % MINUTES_PER_HOUR,
    );

    Ok(vec![format!(
        "set the game clock to {hour:02}:{minute:02} of day {day}"
    )])
}

/// The one `<hour>[:<minute>]` word as a minute of the day, 00:00 to 23:59.
fn clock_minute(args: &[String]) -> Result<u32, String> {
    let usage = || format!("usage: {CLOCK_USAGE}");
    let [time] = args else {
        return Err(usage());
    };

    let (hour, minute) = time.split_once(':').unwrap_or((time, "0"));
    let (Ok(hour), Ok(minute)) = (hour.parse::<u32>(), minute.parse::<u32>()) else {
        return Err(usage());
    };

    if hour >= MINUTES_PER_DAY / MINUTES_PER_HOUR || minute >= MINUTES_PER_HOUR {
        return Err(usage());
    }

    Ok(hour * MINUTES_PER_HOUR + minute)
}

const AVATAR_USAGE: &str = "avatar add <avatar_id> | avatar level <avatar_id> <level>";

fn avatar(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    match args {
        [verb, _] if verb.eq_ignore_ascii_case("add") => avatar_add(world, player, args),
        [verb, rest @ ..] if verb.eq_ignore_ascii_case("level") && rest.len() == 2 => {
            avatar_level(world, player, rest)
        }
        _ => Err(format!("usage: {AVATAR_USAGE}")),
    }
}

/// Names in the language the admin executor set for the op, else English.
fn caller_names<'a>(world: &World, data: &'a ResourcePack) -> Names<'a> {
    let lang = world
        .get_resource::<CallerLang>()
        .map_or(Lang::En, |caller| caller.0);

    Names { index: data.names(), lang }
}

/// Adds an avatar to the roster.
///
/// An owned id is refused, not turned into constellation items.
fn avatar_add(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let data = world.resource::<GameData>().0.clone();
    let names = caller_names(world, &data);
    let id = ArgReader::new(&args[1..])
        .id("avatar_id", NameKind::Avatar, &names)
        .map_err(|error| error.to_string())?;
    let id = AvatarId(id);

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    // The born request refuses a player who already has an avatar.
    if count(world, player) == 0 {
        return Err(format!("{uid} has not chosen a traveler yet"));
    }

    if data.avatar().avatars.get(id).is_none() {
        return Err(format!("no avatar {}", id.0));
    }

    if by_id(world, player, id).is_some() {
        return Err(format!("avatar {} is already owned", id.0));
    }

    match obtain(world, player, id, ActionReasonType::GM, AddNotify::Send) {
        ObtainOutcome::Created { .. } => Ok(vec![format!("added avatar {}", id.0)]),
        outcome => Err(format!("avatar {} not added: {outcome:?}", id.0)),
    }
}

/// Breaks through and levels an owned avatar for free, from `<avatar_id> <level>`.
fn avatar_level(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let data = world.resource::<GameData>().0.clone();
    let names = caller_names(world, &data);
    let mut reader = ArgReader::new(args);
    let id = reader
        .id("avatar_id", NameKind::Avatar, &names)
        .map(AvatarId)
        .map_err(|error| error.to_string())?;
    let level = reader.u32("level").map_err(|error| error.to_string())?;

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let avatar = by_id(world, player, id).ok_or_else(|| format!("{uid} has no avatar {}", id.0))?;

    set_level_by_gm(world, avatar, level)
        .map_err(|error| format!("avatar {} of {uid}: {error}", id.0))?;

    let promote_level = world
        .get::<AvatarCore>(avatar)
        .map_or(0, |core| core.promote_level);

    Ok(vec![format!(
        "avatar {} of {uid} is level {level}, promote level {promote_level}",
        id.0
    )])
}

const TALENT_USAGE: &str = "talent unlock <avatar_id> <count>";

/// The constellation count a talent line may ask for: a 7.2 skill depot lists six talents.
const MAX_CONSTELLATIONS: u32 = 6;

/// Unlocks the first `count` talents of the avatar's current skill depot.
fn talent(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let data = world.resource::<GameData>().0.clone();
    let names = caller_names(world, &data);
    let (id, count) = talent_args(args, &names)?;

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let avatar = by_id(world, player, id).ok_or_else(|| format!("{uid} has no avatar {}", id.0))?;

    let unlocked = unlock_constellations(world, avatar, count)
        .map_err(|error| format!("avatar {} of {uid}: {error}", id.0))?;

    Ok(vec![format!(
        "unlocked {} constellations of avatar {}, {count} in all",
        unlocked.len(),
        id.0
    )])
}

/// The avatar, by id or name, and the constellation count of `unlock <avatar> <count>`.
fn talent_args(args: &[String], names: &Names<'_>) -> Result<(AvatarId, usize), String> {
    let usage = || format!("usage: {TALENT_USAGE}");
    let [unlock, rest @ ..] = args else {
        return Err(usage());
    };

    if !unlock.eq_ignore_ascii_case("unlock") || rest.len() != 2 {
        return Err(usage());
    }

    let mut reader = ArgReader::new(rest);
    let id = reader
        .id("avatar_id", NameKind::Avatar, names)
        .map_err(|error| error.to_string())?;
    let count = reader.u32("count").map_err(|error| error.to_string())?;
    if count > MAX_CONSTELLATIONS {
        return Err(format!("count must be in 0..={MAX_CONSTELLATIONS}"));
    }

    Ok((AvatarId(id), count as usize))
}

const TEAM_USAGE: &str = "team set <avatar_id...>";

/// The Party Setup screen's `SetUpAvatarTeamReq` on the current team, every check applied.
fn team(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || format!("usage: {TEAM_USAGE}");
    let [verb, ids @ ..] = args else {
        return Err(usage());
    };

    if !verb.eq_ignore_ascii_case("set") || ids.is_empty() {
        return Err(usage());
    }

    let guids = team_guids(world, player, ids)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    crate::seam::set_up_current_team(world, player, &guids)
        .map_err(|retcode| format!("team of {uid} not set: {retcode:?}"))?;

    Ok(vec![format!("set the team of {uid} to {}", ids.join(" "))])
}

/// The owned avatars' guids, in the order given, the first one leading the team.
fn team_guids(world: &World, player: Entity, ids: &[String]) -> Result<Vec<Guid>, String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let mut guids = Vec::with_capacity(ids.len());

    for id in ids {
        let id: u32 = id.parse().map_err(|_| format!("usage: {TEAM_USAGE}"))?;
        let guid =
            by_id(world, player, AvatarId(id)).and_then(|avatar| world.get::<ObjectGuid>(avatar));
        let guid = guid.ok_or_else(|| format!("{uid} has no avatar {id}"))?;
        guids.push(guid.0);
    }

    Ok(guids)
}

#[cfg(feature = "feature-gacha")]
const GACHA_USAGE: &str = "gacha reload";

#[cfg(feature = "feature-gacha")]
fn check_gacha_args(reader: &mut ArgReader<'_>) -> Result<(), ArgError> {
    match reader.word("action")? {
        action if action.eq_ignore_ascii_case("reload") => Ok(()),
        action => Err(ArgError::UnknownChoice(action.to_owned())),
    }
}

/// `run_line` already ran `check_gacha_args` on these words.
#[cfg(feature = "feature-gacha")]
fn gacha_line(env: &RuntimeEnv, _: &[String]) -> Result<Vec<String>, String> {
    let (rows, worlds) = crate::seam::gacha::reload(env)?;
    Ok(vec![format!(
        "reloaded {rows} gacha banner rows into {worlds} worlds"
    )])
}

const WEATHER_USAGE: &str =
    "weather sunny|cloudy|rain|thunderstorm|snow|mist|desert [forecasts] | weather clear";

/// Forces a climate by its exact name, and with a count that many forecasts too.
fn weather(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let (climate, count) = weather_args(args)?;
    let area =
        force_climate(world, player, climate).ok_or("the player stands in no weather area")?;
    let forecasts = climate.map_or(0, |climate| force_forecast(world, player, climate, count));

    // A forced climate moves the env animals too.
    if let Some(scene) = world
        .get::<ScenePresence>(player)
        .map(|presence| presence.scene)
    {
        on_weather_change(world, scene);
    }

    Ok(vec![match climate.and_then(ClimateType::name) {
        Some(name) if forecasts > 0 => {
            format!(
                "forced weather area {} to {name} and its next {forecasts} forecasts",
                area.0
            )
        }
        Some(name) => format!("forced weather area {} to {name}", area.0),
        None => format!("cleared weather area {}", area.0),
    }])
}

/// The climate, `None` for `clear`, and how many forecasts take it.
fn weather_args(args: &[String]) -> Result<(Option<ClimateType>, usize), String> {
    let usage = || format!("usage: {WEATHER_USAGE}");
    let Some((word, rest)) = args.split_first() else {
        return Err(usage());
    };

    let count = match rest {
        [] => 0,
        [count] => count.parse().map_err(|_| usage())?,
        _ => return Err(usage()),
    };

    if word.eq_ignore_ascii_case("clear") && rest.is_empty() {
        return Ok((None, 0));
    }

    let bare = strip_prefix_ignoring_case(word, "CLIMATE_");
    let name = format!("CLIMATE_{}", bare.to_ascii_uppercase());

    match ClimateType::from_name(&name) {
        Some(ClimateType::NONE) | None => Err(usage()),
        climate => Ok((climate, count)),
    }
}

const LOCKPOINT_USAGE: &str = "lockpoint <scene_id> <point_id...>";

/// Undoes `unlockmap` on the listed points.
///
/// A quest's own unlock still opens them again.
fn lock_point(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let usage = || format!("usage: {LOCKPOINT_USAGE}");
    let Some((scene, points)) = args.split_first().filter(|(_, points)| !points.is_empty()) else {
        return Err(usage());
    };

    let scene = scene.parse().map(SceneId).map_err(|_| usage())?;
    let mut points = points
        .iter()
        .map(|point| point.parse().map(PointId))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| usage())?;
    points.sort_unstable();
    points.dedup();

    let dropped = relock_points(world, player, scene, &points).map_err(|point| {
        format!("point {point} of scene {scene} is unknown or open from the start")
    })?;

    Ok(vec![format!(
        "locked {dropped} of {} points of scene {scene}",
        points.len()
    )])
}

#[cfg(feature = "feature-activity")]
const ACTDUNGEON_USAGE: &str = "actdungeon effigy <challenge_id> <difficulty> [condition_id...] \
    | actdungeon effigy2 <level_id> <difficulty> [skill_no] \
    | actdungeon slab <dungeon_index> <difficulty> [condition_id...] \
    | actdungeon amusement <stage_id> | actdungeon chess <map_id> \
    | actdungeon irodori <level_id> [--hard] [card_id...] \
    | actdungeon fungus <dungeon_id> | actdungeon fungusplot <dungeon_id> <fungus_id...>";

/// The start requests the client no longer sends: the same checks, then the entry with point 0.
#[cfg(feature = "feature-activity")]
fn act_dungeon(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::activities::fungus_fighter::{start_plot, start_training};

    let start = match fungus_dungeon_arg(args)? {
        Some((dungeon, None)) => start_training(world, player, dungeon),
        Some((dungeon, Some(fungus))) => start_plot(world, player, dungeon, fungus),
        None => start_of(world, player, act_dungeon_arg(args)?)?,
    };

    let start = start.map_err(|retcode| format!("the activity refused: {retcode:?}"))?;
    let dungeon = start.dungeon_id.0;
    crate::seam::enter_activity_dungeon(world, player, start, PointId(0))
        .map_err(|retcode| format!("cannot enter dungeon {dungeon}: {retcode:?}"))?;

    Ok(vec![format!("entering dungeon {dungeon}")])
}

/// The effigy, slab, char amusement, chess and Irodori chess starts, but no fungus or mist trial.
#[cfg(feature = "feature-activity")]
fn start_of(
    world: &World,
    player: Entity,
    request: ActivityDungeon,
) -> Result<Result<DungeonStart, Retcode>, String> {
    use open_shen_feature_activity::activities::chess::start_chess;
    use open_shen_feature_activity::dungeon_context::{
        start_char_amusement, start_effigy, start_effigy_v2, start_slab_loop,
    };

    use open_shen_feature_activity::activities::irodori::start_irodori_chess;

    let start = match request {
        ActivityDungeon::Effigy { challenge_id, difficulty, conditions } => {
            start_effigy(world, player, challenge_id, difficulty, conditions)
        }
        ActivityDungeon::EffigyV2 { level_id, difficulty, skill_no } => {
            start_effigy_v2(world, player, level_id, difficulty, skill_no)
        }
        ActivityDungeon::SlabLoop { dungeon_index, difficulty, conditions } => {
            start_slab_loop(world, player, dungeon_index, difficulty, conditions)
        }
        ActivityDungeon::CharAmusement { stage_id } => {
            start_char_amusement(world, player, stage_id)
        }
        ActivityDungeon::Chess { map_id } => start_chess(world, player, map_id),
        ActivityDungeon::IrodoriChess { level_id, is_hard_map, card_ids } => {
            start_irodori_chess(world, player, level_id, is_hard_map, card_ids)
        }
        ActivityDungeon::FungusFighter(_)
        | ActivityDungeon::MistTrial { .. }
        | ActivityDungeon::TrialAvatar { .. }
        | ActivityDungeon::LeyLine(_)
        | ActivityDungeon::CrystalLink(_)
        | ActivityDungeon::InstableSpray(_)
        | ActivityDungeon::Roguelike(_)
        | ActivityDungeon::RogueDiary { .. } => {
            return Err(format!("usage: {ACTDUNGEON_USAGE}"));
        }
    };

    Ok(start)
}

/// The dungeon and, for a plot dungeon, the picked fungus.
#[cfg(feature = "feature-activity")]
type FungusDungeonArg = (DungeonId, Option<Vec<u32>>);

/// Parses `fungus <dungeon_id>` or `fungusplot <dungeon_id> <fungus_id...>`, else `None`.
#[cfg(feature = "feature-activity")]
fn fungus_dungeon_arg(args: &[String]) -> Result<Option<FungusDungeonArg>, String> {
    let plot = match args
        .first()
        .map(|kind| kind.to_ascii_lowercase())
        .as_deref()
    {
        Some("fungus") => false,
        Some("fungusplot") => true,
        _ => return Ok(None),
    };

    let text = |error: ArgError| error.to_string();
    let mut reader = ArgReader::new(&args[1..]);
    let dungeon = DungeonId(reader.u32("dungeon_id").map_err(text)?);
    if !plot {
        reader.finish().map_err(text)?;
        return Ok(Some((dungeon, None)));
    }

    let mut fungus = vec![reader.u32("fungus_id").map_err(text)?];
    while reader.has_more() {
        fungus.push(reader.u32("fungus_id").map_err(text)?);
    }

    Ok(Some((dungeon, Some(fungus))))
}

#[cfg(feature = "feature-activity")]
const FUNGUS_USAGE: &str = "fungus capture <fungus_id> | fungus cultivate <cultivate_id> <step>";

#[cfg(feature = "feature-activity")]
const EXPEDITION_USAGE: &str = "expedition start <path_id> <avatar_id...> \
    | expedition recall <path_id> | expedition reward <path_id>";

#[cfg(feature = "feature-activity")]
#[derive(Debug, PartialEq, Eq)]
enum ExpeditionAction {
    Start(open_shen_feature_activity::activities::expedition::path::PathStart),
    Recall { path_id: u32 },
    Reward { path_id: u32 },
}

/// The path requests the 7.2 client no longer sends, with the same checks.
#[cfg(feature = "feature-activity")]
fn expedition(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::activities::expedition::path::{recall, start, take_reward};

    let refused = |retcode| format!("the expedition refused: {retcode:?}");
    match expedition_arg(args)? {
        ExpeditionAction::Start(request) => {
            start(world, player, &request).map_err(refused)?;
            Ok(vec![format!("started path {}", request.path_id)])
        }
        ExpeditionAction::Recall { path_id } => {
            recall(world, player, path_id).map_err(refused)?;
            Ok(vec![format!("recalled path {path_id}")])
        }
        ExpeditionAction::Reward { path_id } => {
            let level = take_reward(world, player, path_id).map_err(refused)?;
            Ok(vec![format!(
                "took path {path_id}'s reward at level {level}"
            )])
        }
    }
}

#[cfg(feature = "feature-activity")]
fn expedition_arg(args: &[String]) -> Result<ExpeditionAction, String> {
    use open_shen_feature_activity::activities::expedition::path::PathStart;

    let usage = || format!("usage: {EXPEDITION_USAGE}");
    let Some((action, rest)) = args.split_first() else {
        return Err(usage());
    };

    let mut reader = ArgReader::new(rest);
    let mut number = |what| reader.u32(what).map_err(|error| error.to_string());

    match (action.to_ascii_lowercase().as_str(), rest.len()) {
        ("start", 2..) => {
            let path_id = number("path_id")?;
            let avatars = (1..rest.len()).map(|_| number("avatar_id").map(AvatarId));
            Ok(ExpeditionAction::Start(PathStart {
                path_id,
                avatar_ids: avatars.collect::<Result<_, _>>()?,
                ..PathStart::default()
            }))
        }
        ("recall", 1) => Ok(ExpeditionAction::Recall { path_id: number("path_id")? }),
        ("reward", 1) => Ok(ExpeditionAction::Reward { path_id: number("path_id")? }),
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-activity")]
#[derive(Debug, PartialEq, Eq)]
enum FungusAction {
    Capture { fungus_id: u32 },
    Cultivate { cultivate_id: u32, step: u32 },
}

/// Captures a fungus, or cultivates a cultivate row to a step.
#[cfg(feature = "feature-activity")]
fn fungus(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::activities::fungus_fighter::{capture_by_gm, cultivate_by_gm};

    match fungus_arg(args)? {
        FungusAction::Capture { fungus_id } => {
            capture_by_gm(world, player, fungus_id)
                .map_err(|retcode| format!("fungus {fungus_id} refused: {retcode:?}"))?;
            Ok(vec![format!("captured fungus {fungus_id}")])
        }
        FungusAction::Cultivate { cultivate_id, step } => {
            cultivate_by_gm(world, player, cultivate_id, step)
                .map_err(|retcode| format!("cultivate row {cultivate_id} refused: {retcode:?}"))?;
            Ok(vec![format!(
                "cultivated row {cultivate_id} at step {step}"
            )])
        }
    }
}

#[cfg(feature = "feature-activity")]
fn u32_arg(arg: &str, what: &'static str) -> Result<u32, String> {
    let words = [arg.to_owned()];
    let mut reader = ArgReader::new(&words);
    reader.u32(what).map_err(|error| error.to_string())
}

#[cfg(feature = "feature-activity")]
fn fungus_arg(args: &[String]) -> Result<FungusAction, String> {
    let usage = || format!("usage: {FUNGUS_USAGE}");
    let Some((action, rest)) = args.split_first() else {
        return Err(usage());
    };

    match (action.to_ascii_lowercase().as_str(), rest) {
        ("capture", [fungus_id]) => {
            Ok(FungusAction::Capture { fungus_id: u32_arg(fungus_id, "fungus_id")? })
        }
        ("cultivate", [cultivate_id, step]) => Ok(FungusAction::Cultivate {
            cultivate_id: u32_arg(cultivate_id, "cultivate_id")?,
            step: u32_arg(step, "step")?,
        }),
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-activity")]
const IRODORI_USAGE: &str = "irodori flowerfinish <theme_id>";

/// Finishes a flower theme.
#[cfg(feature = "feature-activity")]
fn irodori(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::activities::irodori::finish_flower_theme_by_gm;

    let theme = irodori_arg(args)?;
    let finished = finish_flower_theme_by_gm(world, player, theme);
    finished.map_err(|retcode| format!("flower theme {theme} refused: {retcode:?}"))?;

    Ok(vec![format!("finished flower theme {theme}")])
}

/// The flower theme id.
#[cfg(feature = "feature-activity")]
fn irodori_arg(args: &[String]) -> Result<u32, String> {
    let usage = || format!("usage: {IRODORI_USAGE}");
    let [action, theme] = args else {
        return Err(usage());
    };

    if !action.eq_ignore_ascii_case("flowerfinish") {
        return Err(usage());
    }

    let mut reader = ArgReader::new(std::slice::from_ref(theme));

    reader.u32("theme_id").map_err(|error| error.to_string())
}

#[cfg(feature = "feature-activity")]
const ACTIVITY_USAGE: &str =
    "activity score <activity_id> <amount> | activity setscorelimit <activity_id> <limit>";

#[cfg(feature = "feature-activity")]
#[derive(Debug, PartialEq, Eq)]
enum ActivityAction {
    Score { activity_id: u32, amount: u32 },
    SetScoreLimit { activity_id: u32, limit: u32 },
}

/// Adds to an activity's score (going over `add_score`), or sets its score limit.
#[cfg(feature = "feature-activity")]
fn activity(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::ids::ActivityId;
    use open_shen_feature_activity::progress::score::{add_score_by_gm, set_score_limit_by_gm};
    use open_shen_feature_activity::record::Activities;

    let (id, reply) = match activity_arg(args)? {
        ActivityAction::Score { activity_id, amount } => {
            let activity = ActivityId(activity_id);
            let reply = add_score_by_gm(world, player, activity, amount).map(|added| {
                let record = world
                    .get::<Activities>(player)
                    .and_then(|all| all.get(activity));
                let (score, limit) =
                    record.map_or((0, 0), |record| (record.score, record.score_limit));
                format!("activity {activity_id}: added {added}, score {score} of limit {limit}")
            });
            (activity_id, reply)
        }
        ActivityAction::SetScoreLimit { activity_id, limit } => {
            let set = set_score_limit_by_gm(world, player, ActivityId(activity_id), limit);
            let reply = set.map(|()| format!("activity {activity_id}: score limit set to {limit}"));
            (activity_id, reply)
        }
    };

    let line = reply.map_err(|retcode| format!("activity {id} refused: {retcode:?}"))?;

    Ok(vec![line])
}

#[cfg(feature = "feature-activity")]
fn activity_arg(args: &[String]) -> Result<ActivityAction, String> {
    let usage = || format!("usage: {ACTIVITY_USAGE}");
    let [action, activity_id, value] = args else {
        return Err(usage());
    };

    match action.to_ascii_lowercase().as_str() {
        "score" => Ok(ActivityAction::Score {
            activity_id: u32_arg(activity_id, "activity_id")?,
            amount: u32_arg(value, "amount")?,
        }),
        "setscorelimit" => Ok(ActivityAction::SetScoreLimit {
            activity_id: u32_arg(activity_id, "activity_id")?,
            limit: u32_arg(value, "limit")?,
        }),
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-activity")]
const CHESS_USAGE: &str = "chess finishmap <map_id> | chess clearmap | chess level <level>";

#[cfg(feature = "feature-activity")]
#[derive(Debug, PartialEq, Eq)]
enum ChessAction {
    FinishMap { map_id: u32 },
    ClearMap,
    Level { level: u32 },
}

/// Finishes a chess map, clears the finished maps or sets the chess level.
#[cfg(feature = "feature-activity")]
fn chess(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::activities::chess::{
        clear_finished_maps_by_gm, finish_map_by_gm, set_level_by_gm,
    };

    let reply = match chess_arg(args)? {
        ChessAction::FinishMap { map_id } => finish_map_by_gm(world, player, map_id)
            .map(|()| format!("finished chess map {map_id}"))
            .map_err(|retcode| format!("chess map {map_id} refused: {retcode:?}")),
        ChessAction::ClearMap => clear_finished_maps_by_gm(world, player)
            .map(|()| "cleared the finished chess maps".to_owned())
            .map_err(|retcode| format!("chess map clear refused: {retcode:?}")),
        ChessAction::Level { level } => set_level_by_gm(world, player, level)
            .map(|()| format!("chess level set to {level}"))
            .map_err(|retcode| format!("chess level {level} refused: {retcode:?}")),
    };

    reply.map(|line| vec![line])
}

#[cfg(feature = "feature-activity")]
fn chess_arg(args: &[String]) -> Result<ChessAction, String> {
    let usage = || format!("usage: {CHESS_USAGE}");
    let Some((action, rest)) = args.split_first() else {
        return Err(usage());
    };

    match (action.to_ascii_lowercase().as_str(), rest) {
        ("finishmap", [map_id]) => {
            Ok(ChessAction::FinishMap { map_id: u32_arg(map_id, "map_id")? })
        }
        ("clearmap", []) => Ok(ChessAction::ClearMap),
        ("level", [level]) => Ok(ChessAction::Level { level: u32_arg(level, "level")? }),
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-role-combat")]
const ROLECOMBAT_USAGE: &str = "rolecombat win | rolecombat reset";

#[cfg(feature = "feature-role-combat")]
#[derive(Debug, PartialEq, Eq)]
enum RoleCombatAction {
    /// A test hook while the act scenes have no group scripts: the act settles won.
    Win,
    Reset,
}

#[cfg(feature = "feature-role-combat")]
fn role_combat(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    match role_combat_arg(args)? {
        RoleCombatAction::Win => {
            let dungeon = crate::seam::role_combat::win_act_by_gm(world, player)?;
            Ok(vec![format!("act dungeon {} settled as won", dungeon.0)])
        }
        RoleCombatAction::Reset => {
            if !open_shen_feature_role_combat::reset_run(world, player) {
                return Err("no Imaginarium Theater run to clear".to_owned());
            }
            Ok(vec!["Imaginarium Theater run cleared".to_owned()])
        }
    }
}

#[cfg(feature = "feature-role-combat")]
fn role_combat_arg(args: &[String]) -> Result<RoleCombatAction, String> {
    match args {
        [action] if action.eq_ignore_ascii_case("win") => Ok(RoleCombatAction::Win),
        [action] if action.eq_ignore_ascii_case("reset") => Ok(RoleCombatAction::Reset),
        _ => Err(format!("usage: {ROLECOMBAT_USAGE}")),
    }
}

#[cfg(all(feature = "world-play", feature = "feature-activity"))]
const HIDEANDSEEK_USAGE: &str = "hideandseek start <map_id> | hideandseek match <map_id> \
     <match_id> | hideandseek endstage | hideandseek end";

#[cfg(all(feature = "world-play", feature = "feature-activity"))]
#[derive(Debug, PartialEq, Eq)]
enum HideAndSeekAction {
    Start(u32),
    /// The world's players as a match's team, so the play carries the match id.
    Match {
        map_id: u32,
        match_id: u32,
    },
    EndStage,
    End,
}

/// Starts a hide and seek play, ends its stage as a success, or ends it.
#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn hide_and_seek(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    use open_shen_world_play::multistage;
    use open_shen_world_play::multistage::hide_and_seek::{HideAndSeekPlay, HideAndSeekStage};

    use crate::seam::activity::hide_and_seek::{
        running_play, start_hide_and_seek, start_hide_and_seek_by_match, world_team,
    };

    let action = hide_and_seek_arg(args)?;
    if let HideAndSeekAction::Match { map_id, match_id } = action {
        let team = world_team(world);
        let index = start_hide_and_seek_by_match(world, player, match_id, map_id, &team)
            .map_err(|retcode| format!("hide and seek refused: {retcode:?}"))?;
        return Ok(vec![format!(
            "hide and seek play {index} started on map {map_id} for match {match_id}"
        )]);
    }

    if let HideAndSeekAction::Start(map_id) = action {
        let index = start_hide_and_seek(world, player, map_id)
            .map_err(|retcode| format!("hide and seek refused: {retcode:?}"))?;
        return Ok(vec![format!(
            "hide and seek play {index} started on map {map_id}"
        )]);
    }

    let play = running_play(world, player).ok_or("no hide and seek play is running")?;
    if action == HideAndSeekAction::EndStage {
        multistage::end_stage(world, play, true);
        return Ok(vec!["hide and seek stage ended".to_owned()]);
    }

    let stage = world.get::<HideAndSeekPlay>(play).map(|held| held.stage);
    // A settling play finishes on its own.
    if stage == Some(HideAndSeekStage::Settle) {
        return Ok(vec!["hide and seek play is settling".to_owned()]);
    }

    multistage::end(world, play, false);

    Ok(vec!["hide and seek play ended".to_owned()])
}

#[cfg(all(feature = "world-play", feature = "feature-activity"))]
fn hide_and_seek_arg(args: &[String]) -> Result<HideAndSeekAction, String> {
    let usage = || format!("usage: {HIDEANDSEEK_USAGE}");
    let Some((action, rest)) = args.split_first() else {
        return Err(usage());
    };

    match (action.to_ascii_lowercase().as_str(), rest) {
        ("start", [map_id]) => {
            let mut reader = ArgReader::new(std::slice::from_ref(map_id));
            let map_id = reader.u32("map_id").map_err(|error| error.to_string())?;
            Ok(HideAndSeekAction::Start(map_id))
        }
        ("match", [_, _]) => {
            let mut reader = ArgReader::new(rest);
            let map_id = reader.u32("map_id").map_err(|error| error.to_string())?;
            let match_id = reader.u32("match_id").map_err(|error| error.to_string())?;
            Ok(HideAndSeekAction::Match { map_id, match_id })
        }
        ("endstage", []) => Ok(HideAndSeekAction::EndStage),
        ("end", []) => Ok(HideAndSeekAction::End),
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-activity")]
const RANKEDMATCH_USAGE: &str = "rankedmatch finish <gallery_id> <score>";

/// Reports a won level of the ranked match play naming the gallery, as its settle would.
#[cfg(feature = "feature-activity")]
fn ranked_match(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_activity::play::level::ranked_match_settled;

    let (gallery_id, score) = ranked_match_arg(args)?;
    let data = world.resource::<GameData>().0.clone();
    let (play, level) = data
        .activity()
        .ranked_match
        .level_of_gallery(gallery_id)
        .ok_or_else(|| format!("no ranked match level names gallery {gallery_id}"))?;

    ranked_match_settled(world, player, gallery_id, true, score, 0);

    Ok(vec![format!("won {play} level {level} with {score}")])
}

#[cfg(feature = "feature-activity")]
fn ranked_match_arg(args: &[String]) -> Result<(u32, u32), String> {
    let usage = || format!("usage: {RANKEDMATCH_USAGE}");
    let [action, numbers @ ..] = args else {
        return Err(usage());
    };

    if numbers.len() != 2 || !action.eq_ignore_ascii_case("finish") {
        return Err(usage());
    }

    let mut reader = ArgReader::new(numbers);
    let text = |error: ArgError| error.to_string();
    let gallery_id = reader.u32("gallery_id").map_err(text)?;
    let score = reader.u32("score").map_err(text)?;

    Ok((gallery_id, score))
}

#[cfg(feature = "feature-activity")]
fn act_dungeon_arg(args: &[String]) -> Result<ActivityDungeon, String> {
    let usage = || format!("usage: {ACTDUNGEON_USAGE}");
    let text = |error: ArgError| error.to_string();
    let mut reader = ArgReader::new(args);
    let kind = reader
        .word("kind")
        .map_err(|_| usage())?
        .to_ascii_lowercase();
    if !matches!(
        kind.as_str(),
        "effigy" | "effigy2" | "slab" | "amusement" | "chess" | "irodori"
    ) {
        return Err(usage());
    }

    let is_hard_map = kind == "irodori" && reader.flag("hard");
    let id = reader.u32("id").map_err(text)?;

    if kind == "amusement" {
        reader.finish().map_err(text)?;
        return Ok(ActivityDungeon::CharAmusement { stage_id: id });
    }

    if kind == "chess" {
        reader.finish().map_err(text)?;
        return Ok(ActivityDungeon::Chess { map_id: id });
    }

    if kind == "irodori" {
        let mut card_ids = std::collections::BTreeSet::new();
        while reader.has_more() {
            card_ids.insert(reader.u32("card_id").map_err(text)?);
        }
        return Ok(ActivityDungeon::IrodoriChess { level_id: id, is_hard_map, card_ids });
    }

    let difficulty = reader.u32("difficulty").map_err(text)?;
    if kind == "effigy2" {
        let skill_no = reader.opt_u32("skill_no", 0, 0..=u32::MAX).map_err(text)?;
        reader.finish().map_err(text)?;
        return Ok(ActivityDungeon::EffigyV2 { level_id: id, difficulty, skill_no });
    }

    let mut conditions = Vec::new();
    while reader.has_more() {
        conditions.push(reader.u32("condition_id").map_err(text)?);
    }

    Ok(match kind.as_str() {
        "effigy" => ActivityDungeon::Effigy { challenge_id: id, difficulty, conditions },
        _ => ActivityDungeon::SlabLoop { dungeon_index: id, difficulty, conditions },
    })
}

#[derive(Debug, PartialEq, Eq)]
struct ReportArgs {
    json: bool,
    main: Option<MainQuestId>,
}

/// `--live` is required: the offline report is the game binary's `quest-report` subcommand.
fn report_args(reader: &mut ArgReader<'_>) -> Result<ReportArgs, ArgError> {
    let (live, json, main) = (
        reader.flag("live"),
        reader.flag("json"),
        reader.flag("main"),
    );

    if !live {
        return Err(ArgError::Missing("--live"));
    }

    let main = match main {
        true => Some(MainQuestId(reader.u32("main_id")?)),
        false => None,
    };

    Ok(ReportArgs { json, main })
}

fn check_report_args(reader: &mut ArgReader<'_>) -> Result<(), ArgError> {
    report_args(reader).map(drop)
}

/// `run_line` already ran `check_report_args` on these words.
fn quest_report_line(env: &RuntimeEnv, args: &[String]) -> Result<Vec<String>, String> {
    let mut reader = ArgReader::new(args);
    let parsed = report_args(&mut reader).and_then(|parsed| reader.finish().map(|()| parsed));
    let parsed = parsed.map_err(|error| error.to_string())?;

    quest_report(env, parsed.json, parsed.main)
}

/// This process's view: each game counts its own failed execs.
pub(crate) fn quest_report(
    env: &RuntimeEnv,
    json: bool,
    main: Option<MainQuestId>,
) -> Result<Vec<String>, String> {
    let failures = env.preset.quest_exec_failures();
    let mut report = report_live(&env.data, env.registry.plugins(), failures);
    if let Some(main) = main {
        if env.data.quest().mains.get(main).is_none() {
            return Err(format!("main {main} is not in MainQuestExcelConfigData"));
        }
        report = only(report, main);
    }

    if json {
        return Ok(vec![render_json(&report)]);
    }

    let mut text = String::new();
    render_text(&report, &mut text);

    Ok(text.lines().map(str::to_owned).collect())
}

fn only(mut report: QuestReport, main: MainQuestId) -> QuestReport {
    report.blocked.retain(|(id, _)| *id == main);
    report.recovered.retain(|(id, _)| *id == main);
    if let Some(failed) = &mut report.failed_execs {
        failed.retain(|(id, _), _| *id == main);
    }

    report.mains = 1;
    report.startable = u32::from(report.blocked.is_empty());
    let reasons = report.blocked.iter().flat_map(|(_, reasons)| reasons);
    report.by_reason = reasons.map(|reason| (reason.kind(), 1)).collect();

    report
}

fn strip_prefix_ignoring_case<'a>(word: &'a str, prefix: &str) -> &'a str {
    match word.get(..prefix.len()) {
        Some(head) if head.eq_ignore_ascii_case(prefix) => &word[prefix.len()..],
        _ => word,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::sync::Arc;
    use std::{env, fs, process, thread};

    use open_shen_ecs::prelude::{Outbox, PlayerIndex, SignalQueue, WallClock, spawn_player};
    use open_shen_player_core::item::BagLimits;
    use open_shen_proto::Packet;
    use open_shen_resources::{
        Area, Lang, NameIndex, NameRow, PackDir, ResourcePack, ResourcesConfig,
    };
    use open_shen_types::{Uid, UnixMillis};

    use super::*;
    use crate::commands::testing::{assert_canonical_round_trips, assert_split_as_listed};
    use crate::coop::availability::QuestBlockUnlocked;
    use crate::runtime::testing::copy_dir;

    #[test]
    fn the_stock_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(stock_commands());
    }

    #[test]
    fn each_stock_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            r#"announce 60 Say "hi" now"#,
            "g @s mora 10",
            "god Lumine off",
            "h @100000002",
            "kick Lumine",
            "online",
            r#"mail @s "Hello there" Body 202:10 104013:2 LIMIT=gm"#,
            "mail @s Hi Body",
            "perm set 7 command.*,-command.give.others",
            r#"permission replace "" command.give"#,
            "setprop @s player_level -1",
            "q ACCEPT @s 35104 Force",
            "quest finish @s 35104",
            "quest finish-parent Lumine 351",
            "recharge @s mcoin 5001",
            "recharge @s battle-pass",
            "spawn Monster @s 21010101 7 8 x5 lv=90 ahead=3",
            "spawn gadget @s 70211101 ah5 count=2",
            "time set 2026-11-30T12:00:00+08:00",
            "time shift +1d",
            "time reset",
            "teleport @s -1.5 2e3 7 3",
            "tp Lumine 1 2 3",
            "unlockmap @s",
        ];

        assert_canonical_round_trips(stock_commands(), &lines);
    }

    /// Every compiled plugin's commands, as the stock game registers them.
    fn plugin_commands() -> Vec<CommandDef<Handler>> {
        let built = crate::builder::GameBuilder::stock().assemble().unwrap();
        let commands = built.registry.commands().iter().cloned();

        commands
            .map(|command| command.map_runs(Handler::World))
            .collect()
    }

    #[test]
    fn the_plugin_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(plugin_commands());
    }

    #[cfg(all(
        feature = "feature-exploration",
        feature = "feature-gcg",
        feature = "feature-home",
        feature = "feature-widget",
        feature = "world-play"
    ))]
    #[test]
    fn each_feature_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "areaexplore @s 70 10%",
            "fishing cast @s 111023 33554433",
            "gallery START @s 89305",
            "gallery stop Lumine 89305",
            "gcg week @s 268 256",
            "gcg level @s 4",
            "gcg deck @s 1101,1201,1301 311101",
            "gcg duel @s boss 220101",
            "gcg duel @s GUIDE_GROUP 0 7066505",
            "gcg hp @s char 1101 0",
            "gcg hp @s card 7 3",
            "gcg dice @s pyro omni",
            "gcg hand @s 322033",
            "grouplink register @s 20160112 2016",
            "grouplink unregister @s 20160112 Force",
            "grouplink clear @s",
            "home unlock_module @s 1",
            "home level @s 9",
            "mpplay match @s 1",
            "mpplay clear @s",
            "sceneplay open @s 2",
            "sceneplay battle @s 2 3",
            "sceneplay battle @s 2 4 300",
            "widget clearcd @s",
            "widget net @s 28050101",
        ];

        let commands = stock_commands().into_iter().chain(plugin_commands());
        assert_canonical_round_trips(commands.collect(), &lines);
    }

    fn index() -> NameIndex {
        let row = |kind, id, name: &str| NameRow { kind, id, name: name.to_owned(), alias: false };
        let english = vec![
            row(NameKind::Item, 104013, "Mystic Enhancement Ore"),
            row(NameKind::Monster, 21010101, "Hilichurl"),
            row(NameKind::Gadget, 70211101, "Chest"),
            row(NameKind::Scene, 3, "BigWorld"),
            row(NameKind::Avatar, 10000032, "Bennett"),
        ];

        NameIndex::from_rows(BTreeMap::from([(Lang::En, english)]))
    }

    #[test]
    fn quest_report_without_live_is_refused() {
        let args = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|&word| word.to_owned()).collect();
            let mut reader = ArgReader::new(&words);
            let parsed = report_args(&mut reader)?;

            reader.finish().map(|()| parsed)
        };

        let shown = |json, main: Option<u32>| Ok(ReportArgs { json, main: main.map(MainQuestId) });

        assert_eq!(args(&[]), Err(ArgError::Missing("--live")));
        assert_eq!(args(&["--json"]), Err(ArgError::Missing("--live")));
        assert_eq!(args(&["--live"]), shown(false, None));
        assert_eq!(
            args(&["--json", "--main", "351", "--live"]),
            shown(true, Some(351))
        );
        assert_eq!(
            args(&["--live", "--main"]),
            Err(ArgError::Missing("main_id"))
        );
        assert_eq!(
            args(&["--live", "--verbose"]),
            Err(ArgError::TrailingArgs("--verbose".to_owned()))
        );
    }

    /// The fixture pack plus Xingqiu, a copy of its traveller, so a born player has one to add.
    fn avatar_pack() -> ResourcePack {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/open-shen-resources/tests/fixtures/pack-minimal"
        );
        let root = env::temp_dir().join(format!(
            "open-shen-game-avatar-{}-{}",
            process::id(),
            thread::current().name().unwrap_or("main").replace(':', "-")
        ));
        copy_dir(Path::new(fixture), &root);

        let append = |file: &str, row: &dyn Fn(&mut serde_json::Value)| {
            let path = root.join(file);
            let mut rows: Vec<serde_json::Value> =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let mut copy = rows[0].clone();
            row(&mut copy);
            rows.push(copy);
            fs::write(&path, serde_json::to_vec(&rows).unwrap()).unwrap();
        };

        append("ExcelBinOutput/AvatarExcelConfigData.json", &|row| {
            row["id"] = XINGQIU.into();
        });

        append("Index/Names/EN.json", &|row| {
            *row = serde_json::json!({ "kind": "AVATAR", "id": XINGQIU, "name": "Xingqiu" });
        });

        let config = ResourcesConfig { path: root.clone() };
        let pack = ResourcePack::load_from(&PackDir::open(&config).unwrap(), &Area::ALL).unwrap();
        fs::remove_dir_all(&root).unwrap();

        pack
    }

    const TRAVELLER: u32 = 10000901;
    const XINGQIU: u32 = 10000025;

    /// A player still on the born screen: no avatar yet.
    fn unborn_world() -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<PlayerIndex>();
        world.insert_resource(GameData(Arc::new(avatar_pack())));
        world.insert_resource(BagLimits::default());
        world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
        world.init_resource::<Outbox>();
        world.init_resource::<SignalQueue>();
        let player = spawn_player(&mut world, Uid(100_000_001)).unwrap();

        (world, player)
    }

    fn avatar_world() -> (World, Entity) {
        let (mut world, player) = unborn_world();
        let born = obtain(
            &mut world,
            player,
            AvatarId(TRAVELLER),
            ActionReasonType::GM,
            AddNotify::Skip,
        );
        assert!(matches!(born, ObtainOutcome::Created { .. }), "{born:?}");
        world.resource_mut::<Outbox>().take();

        (world, player)
    }

    fn add(world: &mut World, player: Entity, line: &str) -> Result<Vec<String>, String> {
        let words = super::args::tokenize(line).unwrap();
        avatar(world, player, &words)
    }

    fn added_notify(world: &mut World) -> Option<u32> {
        let sent = world.resource_mut::<Outbox>().take();
        sent.into_iter().find_map(|sent| match sent.packet {
            Packet::AvatarAddNotify(notify) => notify.avatar.map(|avatar| avatar.avatar_id),
            _ => None,
        })
    }

    #[test]
    fn avatar_add_obtains_a_new_avatar() {
        let (mut world, player) = avatar_world();

        let added = add(&mut world, player, "add 10000025");

        assert_eq!(added, Ok(vec!["added avatar 10000025".to_owned()]));
        assert!(by_id(&world, player, AvatarId(XINGQIU)).is_some());
        assert_eq!(added_notify(&mut world), Some(XINGQIU));
    }

    #[test]
    fn avatar_add_takes_an_english_avatar_name() {
        let (mut world, player) = avatar_world();

        let added = add(&mut world, player, "add xingqiu");
        let owned = add(&mut world, player, "add \"Fixture Traveller\"");

        assert_eq!(added, Ok(vec!["added avatar 10000025".to_owned()]));
        assert_eq!(added_notify(&mut world), Some(XINGQIU));
        assert_eq!(owned, Err("avatar 10000901 is already owned".to_owned()));
    }

    #[test]
    fn names_follow_the_callers_language_and_default_to_english() {
        let (mut world, _) = avatar_world();
        let data = world.resource::<GameData>().0.clone();

        let english = caller_names(&world, &data).lang;
        world.insert_resource(CallerLang(Lang::Chs));
        let chinese = caller_names(&world, &data).lang;

        assert_eq!((english, chinese), (Lang::En, Lang::Chs));
    }

    #[test]
    fn avatar_add_refuses_a_player_still_on_the_born_screen() {
        let (mut world, player) = unborn_world();

        let refused = add(&mut world, player, "add 10000025");

        assert_eq!(
            refused,
            Err("100000001 has not chosen a traveler yet".to_owned())
        );
        assert_eq!(count(&world, player), 0);
    }

    #[test]
    fn avatar_add_refuses_an_owned_or_unknown_avatar_and_a_bad_line() {
        let (mut world, player) = avatar_world();
        let usage = Err(format!("usage: {AVATAR_USAGE}"));

        let cases = [
            (
                "add 10000901",
                Err("avatar 10000901 is already owned".to_owned()),
            ),
            ("add 10000002", Err("no avatar 10000002".to_owned())),
            (
                "add nobody",
                Err("no avatar_id is called nobody".to_owned()),
            ),
            ("add", usage.clone()),
            ("add 10000025 90", usage.clone()),
            ("del 10000025", usage.clone()),
        ];
        for (line, expected) in cases {
            assert_eq!(add(&mut world, player, line), expected, "{line}");
        }

        assert_eq!(count(&world, player), 1);
    }

    #[test]
    fn avatar_level_raises_an_owned_avatar_and_the_promote_level_it_needs() {
        let (mut world, player) = avatar_world();

        let set = add(&mut world, player, "level 10000901 30");

        let reply = "avatar 10000901 of 100000001 is level 30, promote level 1";
        assert_eq!(set, Ok(vec![reply.to_owned()]));
        let avatar = by_id(&world, player, AvatarId(TRAVELLER)).unwrap();
        let core = world.get::<AvatarCore>(avatar).unwrap();
        assert_eq!((core.level, core.promote_level), (30, 1));
        let sent = world.resource_mut::<Outbox>().take();
        assert!(
            sent.iter()
                .any(|sent| matches!(sent.packet, Packet::AvatarPropNotify(_)))
        );
    }

    #[test]
    fn avatar_level_refuses_an_unowned_avatar_a_level_past_the_cap_and_a_bad_line() {
        let (mut world, player) = avatar_world();
        let usage = Err(format!("usage: {AVATAR_USAGE}"));

        let cases = [
            (
                "level 10000025 30",
                Err("100000001 has no avatar 10000025".to_owned()),
            ),
            (
                "level 10000901 41",
                Err("avatar 10000901 of 100000001: level must be in 1..=40".to_owned()),
            ),
            (
                "level 10000901 0",
                Err("avatar 10000901 of 100000001: level must be in 1..=40".to_owned()),
            ),
            (
                "level 10000901 x",
                Err("level must be a number, got x".to_owned()),
            ),
            ("level 10000901", usage.clone()),
            ("level 10000901 30 1", usage),
        ];
        for (line, expected) in cases {
            assert_eq!(add(&mut world, player, line), expected, "{line}");
        }

        let avatar = by_id(&world, player, AvatarId(TRAVELLER)).unwrap();
        assert_eq!(world.get::<AvatarCore>(avatar).unwrap().level, 1);
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn actdungeon_parses_each_kind_and_refuses_a_bad_line() {
        use open_shen_feature_activity::ActivityDungeon;

        let parse = |line: &str| act_dungeon_arg(&super::args::tokenize(line).unwrap());

        let effigy = ActivityDungeon::Effigy {
            challenge_id: 1,
            difficulty: 3,
            conditions: vec![22, 66],
        };

        assert_eq!(parse("effigy 1 3 22 66"), Ok(effigy));
        let v2 = ActivityDungeon::EffigyV2 { level_id: 3, difficulty: 2, skill_no: 3 };
        assert_eq!(parse("EFFIGY2 3 2 3"), Ok(v2));
        let normal = ActivityDungeon::EffigyV2 { level_id: 3, difficulty: 0, skill_no: 0 };
        assert_eq!(parse("effigy2 3 0"), Ok(normal));
        let slab = ActivityDungeon::SlabLoop {
            dungeon_index: 5,
            difficulty: 1,
            conditions: Vec::new(),
        };

        assert_eq!(parse("slab 5 1"), Ok(slab));
        let amusement = ActivityDungeon::CharAmusement { stage_id: 1 };
        assert_eq!(parse("amusement 1"), Ok(amusement));
        let chess = ActivityDungeon::Chess { map_id: 9999 };
        assert_eq!(parse("Chess 9999"), Ok(chess));
        let irodori = |is_hard_map, cards: &[u32]| ActivityDungeon::IrodoriChess {
            level_id: 1,
            is_hard_map,
            card_ids: cards.iter().copied().collect(),
        };

        assert_eq!(parse("irodori 1"), Ok(irodori(false, &[])));
        assert_eq!(parse("irodori 1 --hard 9 7"), Ok(irodori(true, &[7, 9])));
        let usage = Err(format!("usage: {ACTDUNGEON_USAGE}"));
        for refused in ["", "tower 1 1", "3 1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        let bad = [
            "effigy 1",
            "slab 5 1 x",
            "effigy2 3 2 3 4",
            "effigy x 1",
            "amusement 1 2",
            "chess 1 2",
            "chess",
            "irodori",
            "irodori 1 x",
        ];
        for refused in bad {
            assert!(parse(refused).is_err(), "{refused}");
        }

        let fungus = |line: &str| fungus_dungeon_arg(&super::args::tokenize(line).unwrap());
        let dungeon = open_shen_types::DungeonId;
        assert_eq!(fungus("fungus 8101"), Ok(Some((dungeon(8101), None))));
        let picks = Some(vec![1, 5, 9, 10]);
        assert_eq!(
            fungus("FungusPlot 8111 1 5 9 10"),
            Ok(Some((dungeon(8111), picks)))
        );
        assert_eq!(fungus("effigy 1 3 22 66"), Ok(None));
        assert_eq!(fungus(""), Ok(None));
        for refused in [
            "fungus",
            "fungus 8101 1",
            "fungusplot 8111",
            "fungusplot 8111 x",
        ] {
            assert!(fungus(refused).is_err(), "{refused}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn expedition_parses_start_recall_and_reward_and_refuses_a_bad_line() {
        use open_shen_feature_activity::activities::expedition::path::PathStart;

        let parse = |line: &str| expedition_arg(&super::args::tokenize(line).unwrap());

        let start = PathStart {
            path_id: 11,
            avatar_ids: vec![AvatarId(10_000_002), AvatarId(10_000_007)],
            ..PathStart::default()
        };

        assert_eq!(
            parse("start 11 10000002 10000007"),
            Ok(ExpeditionAction::Start(start))
        );
        assert_eq!(
            parse("RECALL 11"),
            Ok(ExpeditionAction::Recall { path_id: 11 })
        );
        assert_eq!(
            parse("reward 3"),
            Ok(ExpeditionAction::Reward { path_id: 3 })
        );
        let usage = Err(format!("usage: {EXPEDITION_USAGE}"));
        for refused in ["", "start 11", "recall", "reward 1 2", "send 1 2 3", "11"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        for refused in ["start x 1", "start 11 1 y", "recall x"] {
            assert!(parse(refused).is_err(), "{refused}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn fungus_parses_capture_and_cultivate_and_refuses_a_bad_line() {
        let parse = |line: &str| fungus_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(
            parse("capture 4"),
            Ok(FungusAction::Capture { fungus_id: 4 })
        );
        let cultivate = FungusAction::Cultivate { cultivate_id: 10, step: 3 };
        assert_eq!(parse("CULTIVATE 10 3"), Ok(cultivate));
        let usage = Err(format!("usage: {FUNGUS_USAGE}"));
        for refused in [
            "",
            "rename 1",
            "capture",
            "4",
            "capture 4 1",
            "cultivate 1",
            "cultivate 1 2 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        for refused in ["capture x", "cultivate 1 x"] {
            assert!(parse(refused).is_err(), "{refused}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn activity_parses_score_and_setscorelimit_and_refuses_a_bad_line() {
        let parse = |line: &str| activity_arg(&super::args::tokenize(line).unwrap());

        let score = ActivityAction::Score { activity_id: 2027, amount: 500 };
        assert_eq!(parse("score 2027 500"), Ok(score));
        let limit = ActivityAction::SetScoreLimit { activity_id: 5111, limit: 6000 };
        assert_eq!(parse("SETSCORELIMIT 5111 6000"), Ok(limit));
        let usage = Err(format!("usage: {ACTIVITY_USAGE}"));
        for refused in [
            "",
            "score",
            "score 2027",
            "score 2027 1 2",
            "setscorelimit 5111",
            "setscore 2027 500",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        for refused in ["score x 1", "score 2027 x", "setscorelimit 5111 -1"] {
            assert!(parse(refused).is_err(), "{refused}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn chess_parses_each_action_and_refuses_a_bad_line() {
        let parse = |line: &str| chess_arg(&super::args::tokenize(line).unwrap());

        let finish = ChessAction::FinishMap { map_id: 9999 };
        assert_eq!(parse("finishmap 9999"), Ok(finish));
        assert_eq!(parse("CLEARMAP"), Ok(ChessAction::ClearMap));
        assert_eq!(parse("level 3"), Ok(ChessAction::Level { level: 3 }));
        let usage = Err(format!("usage: {CHESS_USAGE}"));
        for refused in [
            "",
            "finishmap",
            "clearmap 1",
            "level",
            "level 1 2",
            "points 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("finishmap x").is_err());
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn irodori_parses_flowerfinish_and_refuses_a_bad_line() {
        let parse = |line: &str| irodori_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("flowerfinish 3"), Ok(3));
        assert_eq!(parse("FLOWERFINISH 1"), Ok(1));
        let usage = Err(format!("usage: {IRODORI_USAGE}"));
        for refused in ["", "clear", "flowerfinish", "3", "flowerfinish 1 2"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("flowerfinish x").is_err());
    }

    #[cfg(feature = "feature-role-combat")]
    #[test]
    fn rolecombat_takes_win_or_reset() {
        let parse = |line: &str| role_combat_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("win"), Ok(RoleCombatAction::Win));
        assert_eq!(parse("WIN"), Ok(RoleCombatAction::Win));
        assert_eq!(parse("reset"), Ok(RoleCombatAction::Reset));
        let usage = Err(format!("usage: {ROLECOMBAT_USAGE}"));
        for refused in ["", "lose", "win 1", "reset 1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-activity")]
    #[test]
    fn rankedmatch_parses_a_finish_and_refuses_a_bad_line() {
        let parse = |line: &str| ranked_match_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("finish 90402 4000"), Ok((90_402, 4000)));
        assert_eq!(parse("FINISH 90606 0"), Ok((90_606, 0)));
        let usage = Err(format!("usage: {RANKEDMATCH_USAGE}"));
        for refused in [
            "",
            "finish",
            "finish 90402",
            "finish 90402 1 2",
            "start 90402 1",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("finish x 1").is_err());
        assert!(parse("finish 90402 -1").is_err());
    }

    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    #[test]
    fn hideandseek_parses_each_action_and_refuses_a_bad_line() {
        let parse = |line: &str| hide_and_seek_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(
            parse("start 1001039"),
            Ok(HideAndSeekAction::Start(1_001_039))
        );
        let matched = HideAndSeekAction::Match { map_id: 1_001_039, match_id: 1001 };
        assert_eq!(parse("match 1001039 1001"), Ok(matched));
        assert_eq!(parse("ENDSTAGE"), Ok(HideAndSeekAction::EndStage));
        assert_eq!(parse("end"), Ok(HideAndSeekAction::End));
        let usage = Err(format!("usage: {HIDEANDSEEK_USAGE}"));
        for refused in [
            "",
            "start",
            "end 1",
            "endstage 1",
            "stop",
            "start 1 2",
            "match 1",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("start x").is_err());
    }

    #[test]
    fn abysswar_takes_start_a_map_and_one_id() {
        let parse = |line: &str| abyss_war_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("start level 10"), Ok((AbyssWarMap::Level, 10)));
        let region = Ok((AbyssWarMap::LimitRegion, 20238015));
        assert_eq!(parse("START Region 20238015"), region);
        let usage = Err(format!("usage: {ABYSSWAR_USAGE}"));
        for refused in [
            "",
            "start",
            "start level",
            "start level x",
            "start level -1",
            "start area 10",
            "set level 10",
            "start level 10 11",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn dailytask_takes_set_with_task_ids_or_a_bare_claim() {
        let parse = |line: &str| daily_task_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("set 43211"), Ok(DailyTaskAction::Set(vec![43211])));
        let two = DailyTaskAction::Set(vec![43211, 43060]);
        assert_eq!(parse("SET 43211 43060"), Ok(two));
        assert_eq!(parse("claim"), Ok(DailyTaskAction::Claim));
        assert_eq!(parse("CLAIM"), Ok(DailyTaskAction::Claim));
        assert_eq!(parse("resetvar"), Ok(DailyTaskAction::ResetVar(None)));
        let one = DailyTaskAction::ResetVar(Some(42340));
        assert_eq!(parse("RESETVAR 42340"), Ok(one));
        let usage = Err(format!("usage: {DAILYTASK_USAGE}"));
        let refused = ["", "set", "add 43211", "set x", "set 43211 -1", "claim 1"];
        let refused_reset = ["resetvar x", "resetvar 1 2", "resetvar -1"];
        for refused in refused.into_iter().chain(refused_reset) {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn clock_reads_an_hour_or_an_hour_and_minute_of_the_day() {
        let parse = |line: &str| clock_minute(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("0"), Ok(0));
        assert_eq!(parse("7"), Ok(420));
        assert_eq!(parse("06:30"), Ok(390));
        assert_eq!(parse("23:59"), Ok(1439));
        let usage = Err(format!("usage: {CLOCK_USAGE}"));
        for refused in ["", "24", "12:60", "7:", ":30", "x", "-1", "7:30 2", "7.5"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn talent_reads_unlock_an_avatar_and_a_count_up_to_six() {
        let index = index();
        let names = Names { index: &index, lang: Lang::En };
        let parse = |line: &str| talent_args(&super::args::tokenize(line).unwrap(), &names);

        assert_eq!(parse("unlock 10000032 6"), Ok((AvatarId(10000032), 6)));
        assert_eq!(parse("UNLOCK bennett 0"), Ok((AvatarId(10000032), 0)));
        assert_eq!(
            parse("unlock 10000032 7"),
            Err("count must be in 0..=6".to_owned())
        );
        assert_eq!(
            parse("unlock 10000032 x"),
            Err("count must be a number, got x".to_owned())
        );
        let usage = Err(format!("usage: {TALENT_USAGE}"));
        for refused in [
            "",
            "unlock",
            "unlock 10000032",
            "lock 10000032 1",
            "unlock 1 2 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn daily_takes_only_refresh() {
        let parse = |line: &str| daily_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("refresh"), Ok(()));
        assert_eq!(parse("REFRESH"), Ok(()));
        let usage = Err(format!("usage: {DAILY_USAGE}"));
        for refused in ["", "reset", "refresh now"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn weather_takes_a_climate_name_in_any_case_and_a_forecast_count_or_clear() {
        let parse = |line: &str| weather_args(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("rain"), Ok((Some(ClimateType(3)), 0)));
        assert_eq!(parse("Thunderstorm"), Ok((Some(ClimateType(4)), 0)));
        assert_eq!(parse("CLIMATE_SNOW 3"), Ok((Some(ClimateType(5)), 3)));
        assert_eq!(parse("clear"), Ok((None, 0)));
        let usage = Err(format!("usage: {WEATHER_USAGE}"));
        for refused in [
            "",
            "none",
            "climate_none",
            "hail",
            "3",
            "rain x",
            "rain -1",
            "rain 3 4",
            "clear 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn lockpoint_relocks_the_listed_points_and_refuses_a_bad_line() {
        use open_shen_ecs::prelude::{WorldKind, WorldOwner};
        use open_shen_player_core::scene_progress::{is_point_unlocked, unlock_point};

        let (mut world, player) = unborn_world();
        world.insert_resource(WorldOwner { uid: Uid(100_000_001), kind: WorldKind::Big });
        let (teyvat, waypoint) = (SceneId(3), PointId(1));
        assert!(unlock_point(&mut world, player, teyvat, waypoint));
        let run = |world: &mut World, line: &str| {
            lock_point(world, player, &super::args::tokenize(line).unwrap())
        };

        let locked = run(&mut world, "3 1 1");
        let again = run(&mut world, "3 1");
        let unknown = run(&mut world, "3 1 404");

        assert_eq!(
            locked,
            Ok(vec!["locked 1 of 1 points of scene 3".to_owned()])
        );
        assert_eq!(
            again,
            Ok(vec!["locked 0 of 1 points of scene 3".to_owned()])
        );
        assert!(!is_point_unlocked(&world, player, teyvat, waypoint));
        let refused = "point 404 of scene 3 is unknown or open from the start";
        assert_eq!(unknown, Err(refused.to_owned()));
        for bad in ["", "3", "x 1", "3 y"] {
            let usage = Err(format!("usage: {LOCKPOINT_USAGE}"));
            assert_eq!(run(&mut world, bad), usage, "{bad}");
        }
    }

    #[test]
    fn chatban_sets_the_end_from_now_and_off_lifts_it() {
        let (mut world, player) = unborn_world();
        let run = |world: &mut World, line: &str| {
            chat_ban(world, player, &super::args::tokenize(line).unwrap())
        };

        let banned = run(&mut world, "60");
        let block = world.get::<ChatBlock>(player).copied();
        let lifted = run(&mut world, "OFF");

        let until = "banned 100000001 from chat until 1795003260".to_owned();
        assert_eq!(banned, Ok(vec![until]));
        assert_eq!(block, Some(ChatBlock { end_secs: 1_795_003_260 }));
        let lift = "lifted the chat ban of 100000001".to_owned();
        assert_eq!(lifted, Ok(vec![lift]));
        assert_eq!(world.get::<ChatBlock>(player), Some(&ChatBlock::default()));
        for bad in ["", "0", "-5", "x", "60 60"] {
            let usage = Err(format!("usage: {CHATBAN_USAGE}"));
            assert_eq!(run(&mut world, bad), usage, "{bad}");
        }
    }

    #[test]
    fn team_guids_follow_the_given_order_and_refuse_an_avatar_not_owned() {
        let (mut world, player) = avatar_world();
        obtain(
            &mut world,
            player,
            AvatarId(XINGQIU),
            ActionReasonType::GM,
            AddNotify::Skip,
        );
        let guid = |id| {
            let avatar = by_id(&world, player, AvatarId(id)).unwrap();
            world.get::<ObjectGuid>(avatar).unwrap().0
        };

        let words = |line: &str| super::args::tokenize(line).unwrap();

        let ordered = team_guids(&world, player, &words("10000025 10000901"));
        assert_eq!(ordered, Ok(vec![guid(XINGQIU), guid(TRAVELLER)]));
        let missing = team_guids(&world, player, &words("10000901 10000030"));
        assert_eq!(missing, Err("100000001 has no avatar 10000030".to_owned()));
        let bad = team_guids(&world, player, &words("10000901 x"));
        assert_eq!(bad, Err(format!("usage: {TEAM_USAGE}")));
    }

    #[test]
    fn team_takes_set_and_at_least_one_avatar() {
        let (mut world, player) = avatar_world();
        for bad in ["", "set", "add 10000901"] {
            let words = super::args::tokenize(bad).unwrap();
            let usage = Err(format!("usage: {TEAM_USAGE}"));
            assert_eq!(team(&mut world, player, &words), usage, "{bad}");
        }
    }

    #[test]
    fn questblock_unlock_marks_the_player_and_normal_clears_it() {
        let (mut world, player) = unborn_world();
        let run = |world: &mut World, line: &str| {
            quest_block(world, player, &super::args::tokenize(line).unwrap())
        };

        let unlocked = run(&mut world, "unlock");
        let marked = world.get::<QuestBlockUnlocked>(player).is_some();
        let normal = run(&mut world, "NORMAL");

        let unlock_line = "co-op of 100000001 now ignores its blocking quests".to_owned();
        assert_eq!(unlocked, Ok(vec![unlock_line]));
        assert!(marked);
        let normal_line = "co-op of 100000001 honours its blocking quests again".to_owned();
        assert_eq!(normal, Ok(vec![normal_line]));
        assert!(world.get::<QuestBlockUnlocked>(player).is_none());
        for bad in ["", "on", "unlock normal"] {
            let usage = Err(format!("usage: {QUEST_BLOCK_USAGE}"));
            assert_eq!(run(&mut world, bad), usage, "{bad}");
        }
    }
}
