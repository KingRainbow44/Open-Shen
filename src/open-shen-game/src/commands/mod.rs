//! Admin commands: specs, the registry, the shared line path and the stock commands.

pub mod args;
pub mod combat;
pub(crate) mod handle;
pub mod handler;
mod hooks;
pub mod lookup;
pub mod players;
pub mod registry;
pub mod remote;
mod scene;
mod time;

use std::ops::RangeInclusive;
use std::sync::Arc;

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
use open_shen_player_core::basic::props::PlayerProp;
use open_shen_player_core::scene_progress::relock_points;
use open_shen_player_quest::daily::{claim_by_gm, reset_vars_by_gm, set_by_gm};
use open_shen_player_quest::exec::state::{ABYSS_WAR_STARTED, AbyssWarMap, set_abyss_war_state};
use open_shen_player_quest::gate::report::{QuestReport, render_json, render_text, report_live};
use open_shen_player_quest::talk::on_talk;
use open_shen_proto::game::{ActionReasonType, ClientReconnectNotify};
#[cfg(feature = "feature-gcg")]
use open_shen_proto::game::{GCGDiceSideType, GCGLevelType};
use open_shen_resources::{Lang, NameKind, ResourcePack};
use open_shen_transport::admin::{
    AdminOp, AnnounceOp, GodmodeOp, GrantItemsOp, GrantProductOp, HealOp, KickOp, OnlineCountOp,
    ProductKind, QuestAction, QuestOp, SendMailOp, SetPropOp, SpawnKind, SpawnOp, TeleportOp,
    UnlockMapOp, admin_op,
};
#[cfg(feature = "feature-gcg")]
use open_shen_transport::proto::{GcgGmDice, GcgGmHand, GcgGmHp, GcgGmReq, gcg_gm_req};
use open_shen_transport::proto::{ReplacePermissionsReq, SetPermissionsReq};
#[cfg(feature = "feature-widget")]
use open_shen_types::MonsterId;
#[cfg(feature = "feature-gcg")]
use open_shen_types::Uid;
use open_shen_types::{
    AvatarId, EntityId, Guid, ItemCount, ItemId, MainQuestId, PointId, SceneId, TalkId,
};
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

use args::{ArgError, ArgReader, Names};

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
    /// Parsed here into a stock op that `AdminRouter` sends wherever its owner is.
    Op(OpParser),
    /// A builder command: args travel raw as `AdminOp::Custom` and run on the target's world.
    Custom(CustomExec),
    /// Runs on the game process that read the line, with no target: quest-report.
    Local { check: LocalCheck, exec: LocalExec },
    /// Answered by the frontend itself.
    Builtin(Builtin),
    /// An account call the frontend makes through the router, the caller's own set as `held`.
    Account(AccountParser),
}

pub type OpParser = fn(&mut ArgReader<'_>, &Names<'_>) -> Result<AdminOp, ArgError>;

pub type CustomExec = fn(&mut World, Entity, &[String]) -> Result<Vec<String>, String>;

/// Runs in `run_line`, so a bad line answers with its usage and leaves no audit row.
pub type LocalCheck = fn(&mut ArgReader<'_>) -> Result<(), ArgError>;

pub type LocalExec = fn(&RuntimeEnv, &[String]) -> Result<Vec<String>, String>;

pub type AccountParser = fn(&mut ArgReader<'_>) -> Result<AccountCall, ArgError>;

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

const GIVE_COUNT: RangeInclusive<u32> = 1..=1_000_000;
const ANNOUNCE_SECONDS: RangeInclusive<u32> = 1..=3600;
const ANNOUNCE_CHARS: RangeInclusive<usize> = 1..=500;
const MAIL_ATTACHMENTS: RangeInclusive<usize> = 0..=10;
pub(crate) const SPAWN_COUNT: RangeInclusive<u32> = 1..=50;
pub(crate) const MONSTER_LEVEL: RangeInclusive<u32> = 1..=200;
pub(crate) const SPAWN_AHEAD_M: RangeInclusive<u32> = 0..=100;

/// The client's prop names carry it, and `prop` takes a name with or without it.
const PROP_PREFIX: &str = "PROP_";

pub fn stock() -> Vec<CommandSpec> {
    #[cfg_attr(
        not(any(
            feature = "feature-activity",
            feature = "feature-exploration",
            feature = "feature-gacha",
            feature = "feature-role-combat",
            feature = "world-play"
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
            name: "give",
            aliases: &["g"],
            usage: "give <item_id> [count]",
            summary: "grant an item",
            node: Some("command.give"),
            target: TargetRule::Player,
            kind: SpecKind::Op(give),
        },
        CommandSpec {
            name: "tp",
            aliases: &["teleport"],
            usage: "tp <x> <y> <z> [scene_id]",
            summary: "teleport to a position",
            node: Some("command.tp"),
            target: TargetRule::Online,
            kind: SpecKind::Op(teleport),
        },
        CommandSpec {
            name: "spawn",
            aliases: &[],
            usage: "spawn monster <id> [count [level [affix_id...]]] [--ahead <m>] \
                | spawn gadget <id> [count] [--ahead <m>]",
            summary: "spawn monsters or gadgets at the player",
            node: Some("command.spawn"),
            target: TargetRule::Online,
            kind: SpecKind::Op(spawn),
        },
        CommandSpec {
            name: "prop",
            aliases: &["setprop"],
            usage: "prop <prop_name> <value>",
            summary: "set a player property",
            node: Some("command.setprop"),
            target: TargetRule::Online,
            kind: SpecKind::Op(prop),
        },
        CommandSpec {
            name: "unlockmap",
            aliases: &[],
            usage: "unlockmap",
            summary: "unlock every waypoint, area and map fog",
            node: Some("command.unlockmap"),
            target: TargetRule::Online,
            kind: SpecKind::Op(unlock_map),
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
            name: "godmode",
            aliases: &["god"],
            usage: "godmode on|off",
            summary: "make the player's avatars take no damage",
            node: Some("command.godmode"),
            target: TargetRule::Online,
            kind: SpecKind::Op(godmode),
        },
        CommandSpec {
            name: "quest",
            aliases: &["q"],
            usage: "quest accept|finish <quest_id> [--force] | quest clear|finish-parent <main_id>",
            summary: "accept or finish a quest, restart or finish a main; --force skips the gate",
            node: Some("command.quest"),
            target: TargetRule::Online,
            kind: SpecKind::Op(quest),
        },
        CommandSpec {
            name: "quest-report",
            aliases: &["questreport"],
            usage: "quest-report --live [--json] [--main <id>]",
            summary: "which main quests the gate blocks, with this game's failed execs",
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
            name: "heal",
            aliases: &["h"],
            usage: "heal",
            summary: "revive the field team and refill its HP",
            node: Some("command.heal"),
            target: TargetRule::Online,
            kind: SpecKind::Op(heal),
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
            name: "kick",
            aliases: &[],
            usage: "kick",
            summary: "disconnect the player",
            node: Some("command.kick"),
            target: TargetRule::Online,
            kind: SpecKind::Op(kick),
        },
        CommandSpec {
            name: "list",
            aliases: &["online"],
            usage: "list",
            summary: "count the players online on each game",
            node: Some("command.list"),
            target: TargetRule::None,
            kind: SpecKind::Op(online_count),
        },
        CommandSpec {
            name: "announce",
            aliases: &[],
            usage: "announce <seconds> <text...>",
            summary: "show a banner to every online player",
            node: Some("command.announce"),
            target: TargetRule::None,
            kind: SpecKind::Op(announce),
        },
        CommandSpec {
            name: "mail",
            aliases: &[],
            usage: "mail <title> <body> [item_id:count...] [--item-limit-type <type>]",
            summary: "send a mail with up to 10 attachments",
            node: Some("command.mail"),
            target: TargetRule::Player,
            kind: SpecKind::Op(mail),
        },
        CommandSpec {
            name: "recharge",
            aliases: &[],
            usage: "recharge mcoin|card <config_id> | recharge battle-pass",
            summary: "grant a recharge product as if it were bought",
            node: Some("command.recharge"),
            target: TargetRule::Online,
            kind: SpecKind::Op(recharge),
        },
        CommandSpec {
            name: "time",
            aliases: &[],
            usage: time::TIME_USAGE,
            summary: "move the region's game clock, or put it back to real time",
            node: Some("command.time"),
            target: TargetRule::None,
            kind: SpecKind::Op(time::parse),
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
            name: "permission",
            aliases: &["perm"],
            usage: "permission set <account_id> <P,...> | permission replace <FROM> <TO>",
            summary: "set an account's permissions, or swap one set for another on every account",
            node: Some("admin.account.permissions"),
            target: TargetRule::None,
            kind: SpecKind::Account(permission),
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
        #[cfg(feature = "feature-exploration")]
        CommandSpec {
            name: "grouplink",
            aliases: &[],
            usage: GROUP_LINK_USAGE,
            summary: "register, unregister, activate or finish a group link bundle, or clear them",
            node: Some("command.grouplink"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(group_link),
        },
        #[cfg(feature = "feature-exploration")]
        CommandSpec {
            name: "areaexplore",
            aliases: &[],
            usage: AREA_EXPLORE_USAGE,
            summary: "set the explore points or percent of a level 1 area of the player's scene",
            node: Some("command.areaexplore"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(area_explore),
        },
        #[cfg(feature = "feature-widget")]
        CommandSpec {
            name: "widget",
            aliases: &[],
            usage: WIDGET_USAGE,
            summary: "clear every gadget cooldown of the player, or cast Linnea's net at an animal",
            node: Some("command.widget"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(widget),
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
        #[cfg(feature = "feature-gcg")]
        CommandSpec {
            name: "gcg",
            aliases: &[],
            usage: GCG_USAGE,
            summary: "card game test hooks: weekly guests, test deck, duel start, duel HP and dice",
            node: Some("command.gcg"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(gcg),
        },
        #[cfg(feature = "feature-home")]
        CommandSpec {
            name: "home",
            aliases: &[],
            usage: HOME_USAGE,
            summary: "unlock a Serenitea Pot realm, the first one also creating the home",
            node: Some("command.home"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(home),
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
    #[cfg(feature = "feature-exploration")]
    specs.push(CommandSpec {
        name: "fishing",
        aliases: &[],
        usage: crate::seam::exploration::fishing::FISHING_USAGE,
        summary: "choose a pool fish for the target's next bite, as a cast at the pool would",
        node: Some("command.fishing"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(crate::seam::exploration::fishing::console),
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
    #[cfg(feature = "world-play")]
    specs.push(CommandSpec {
        name: "sceneplay",
        aliases: &[],
        usage: SCENEPLAY_USAGE,
        summary: "open or close one of the player's scene plays, or drive its battle",
        node: Some("command.sceneplay"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(scene_play),
    });
    #[cfg(feature = "world-play")]
    specs.push(CommandSpec {
        name: "mpplay",
        aliases: &[],
        usage: MPPLAY_USAGE,
        summary: "open, close, clear or match the player's mp plays",
        node: Some("command.mpplay"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(mp_play),
    });
    #[cfg(feature = "world-play")]
    specs.push(CommandSpec {
        name: "gallery",
        aliases: &[],
        usage: GALLERY_USAGE,
        summary: "start or stop a gallery in the player's scene",
        node: Some("command.gallery"),
        target: TargetRule::Online,
        kind: SpecKind::Custom(gallery),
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

    Names { index: data.names(), lang, quests: data.quest() }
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

#[cfg(feature = "feature-exploration")]
const GROUP_LINK_USAGE: &str = "grouplink register <bundle_id> <activity_id> \
    | grouplink unregister <bundle_id> [force] | grouplink activate|finish <bundle_id> \
    | grouplink clear";

/// Edits the group link bundles, which are the world owner's, so only in the target's own world.
#[cfg(feature = "feature-exploration")]
fn group_link(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_ecs::prelude::WorldOwner;
    use open_shen_feature_exploration::open_world::group_link;

    let usage = || format!("usage: {GROUP_LINK_USAGE}");
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    if world
        .get_resource::<WorldOwner>()
        .is_none_or(|owner| owner.uid != uid)
    {
        return Err(format!("{uid} is not in their own world"));
    }

    let [verb, rest @ ..] = args else {
        return Err(usage());
    };

    let id = |word: &String| word.parse::<u32>().map_err(|_| usage());

    let (done, ok) = match (verb.to_ascii_lowercase().as_str(), rest) {
        ("clear", []) => {
            group_link::clear(world, player);
            return Ok(vec!["cleared every group link bundle".to_owned()]);
        }
        ("register", [bundle, activity]) => (
            "registered",
            group_link::register(world, player, id(bundle)?, id(activity)?),
        ),
        ("unregister", [bundle]) => (
            "unregistered",
            group_link::unregister(world, player, id(bundle)?, false),
        ),
        ("unregister", [bundle, force]) if force.eq_ignore_ascii_case("force") => (
            "unregistered",
            group_link::unregister(world, player, id(bundle)?, true),
        ),
        ("activate", [bundle]) => (
            "activated",
            group_link::activate(world, player, id(bundle)?),
        ),
        ("finish", [bundle]) => ("finished", group_link::finish(world, player, id(bundle)?)),
        _ => return Err(usage()),
    };

    let bundle = &rest[0];

    if ok {
        Ok(vec![format!("{done} bundle {bundle}")])
    } else {
        Err(format!("bundle {bundle} refused"))
    }
}

#[cfg(feature = "feature-exploration")]
const AREA_EXPLORE_USAGE: &str = "areaexplore <area_id> <points>|<percent>%";

/// Sets an area's explore points, which the client reads when a panel asks for them.
#[cfg(feature = "feature-exploration")]
fn area_explore(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let (area, to) = area_explore_arg(args)?;
    let points =
        open_shen_feature_exploration::city::explore::set_points_by_gm(world, player, area, to)
            .map_err(|error| error.to_string())?;

    Ok(vec![format!("area {area} set to {points} explore points")])
}

#[cfg(feature = "feature-exploration")]
fn area_explore_arg(
    args: &[String],
) -> Result<(u32, open_shen_feature_exploration::city::explore::GmExplore), String> {
    use open_shen_feature_exploration::city::explore::GmExplore;

    let usage = || format!("usage: {AREA_EXPLORE_USAGE}");
    let [area, amount] = args else {
        return Err(usage());
    };

    let area = area.parse().map_err(|_| usage())?;
    let to = match amount.strip_suffix('%') {
        Some(percent) => GmExplore::Percent(percent.parse().map_err(|_| usage())?),
        None => GmExplore::Points(amount.parse().map_err(|_| usage())?),
    };

    Ok((area, to))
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

#[cfg(feature = "feature-widget")]
const WIDGET_USAGE: &str = "widget clearcd | widget catch <monster_id> | widget net <monster_id>";

/// Linnea's `CaptureAnimalByAvatar` tags in the 7.2 data.
#[cfg(feature = "feature-widget")]
const AVATAR_NET_TAGS: [u32; 3] = [1001, 1002, 1003];

#[cfg(feature = "feature-widget")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WidgetOp {
    ClearCooldowns,
    Catch(MonsterId),
    Net(MonsterId),
}

/// For a cooldown left by a rewound clock, or a catch tested without Linnea's arrow.
#[cfg(feature = "feature-widget")]
fn widget(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    match widget_arg(args)? {
        WidgetOp::ClearCooldowns => {
            let cleared = open_shen_feature_widget::cooldown::clear(world, player);

            Ok(vec![format!("cleared {cleared} widget cooldown groups")])
        }
        WidgetOp::Catch(id) => avatar_catch(world, player, id),
        WidgetOp::Net(id) => net_catch(world, player, id),
    }
}

/// Linnea's arrow settled at once from the current avatar, at the nearest such monster in view.
#[cfg(feature = "feature-widget")]
fn avatar_catch(
    world: &mut World,
    player: Entity,
    monster: MonsterId,
) -> Result<Vec<String>, String> {
    use open_shen_world_ability::AvatarCaptureRequested;
    use open_shen_world_scene::team::current_avatar;

    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let avatar = current_avatar(world, player).ok_or("no avatar on the field")?;
    let avatar_id = world
        .get::<open_shen_ecs::seam::Avatar>(avatar)
        .ok_or("no avatar on the field")?
        .avatar_id;
    let target = nearest_in_view(world, player, avatar, monster)
        .ok_or_else(|| format!("no monster {monster} in view"))?;

    let requested = AvatarCaptureRequested {
        uid,
        avatar: avatar_id,
        target,
        capture_tags: AVATAR_NET_TAGS.to_vec(),
    };

    crate::seam::settle_avatar_catch(world, &requested)?;

    Ok(vec![format!("{uid} caught monster {monster}")])
}

/// The slotted net's `WidgetCaptureAnimalReq`, as the client sends it once the net hits.
#[cfg(feature = "feature-widget")]
fn net_catch(world: &mut World, player: Entity, monster: MonsterId) -> Result<Vec<String>, String> {
    use open_shen_feature_widget::slot::WidgetSlots;
    use open_shen_proto::game::WidgetCaptureAnimalReq;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::team::current_avatar;

    let material = world
        .get::<WidgetSlots>(player)
        .and_then(|slots| slots.quick_use)
        .ok_or("no gadget slotted")?;
    let avatar = current_avatar(world, player).ok_or("no avatar on the field")?;
    let target = nearest_in_view(world, player, avatar, monster)
        .ok_or_else(|| format!("no monster {monster} in view"))?;
    let entity_id = world.get::<InScene>(target).ok_or("the monster left")?.id;

    let req = WidgetCaptureAnimalReq {
        entity_id: entity_id.raw(),
        material_id: material.0,
        ..WidgetCaptureAnimalReq::default()
    };

    match crate::seam::capture_by_console(world, player, req) {
        0 => Ok(vec![format!("net {} caught monster {monster}", material.0)]),
        retcode => Err(format!("net {} refused: retcode {retcode}", material.0)),
    }
}

/// The player's visible monster of that id closest to `avatar`.
#[cfg(feature = "feature-widget")]
fn nearest_in_view(
    world: &World,
    player: Entity,
    avatar: Entity,
    monster: MonsterId,
) -> Option<Entity> {
    use open_shen_world_gadget::monster::Monster;
    use open_shen_world_scene::aoi::PlayerView;
    use open_shen_world_scene::entity::Transform;

    let from = world.get::<Transform>(avatar)?.pos;
    let view = world.get::<PlayerView>(player)?;
    let mut candidates = Vec::new();
    for &entity in view.visible.keys() {
        let is_it = world
            .get::<Monster>(entity)
            .is_some_and(|it| it.monster_id == monster);
        if let (true, Some(at)) = (is_it, world.get::<Transform>(entity)) {
            candidates.push((from.distance(at.pos), entity));
        }
    }

    let nearest = candidates.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));

    nearest.map(|(_, entity)| entity)
}

#[cfg(feature = "feature-widget")]
fn widget_arg(args: &[String]) -> Result<WidgetOp, String> {
    let usage = || format!("usage: {WIDGET_USAGE}");
    match args {
        [action] if action.eq_ignore_ascii_case("clearcd") => Ok(WidgetOp::ClearCooldowns),
        [action, monster] if action.eq_ignore_ascii_case("catch") => {
            let monster: u32 = monster.parse().map_err(|_| usage())?;
            if monster == 0 {
                return Err(usage());
            }
            Ok(WidgetOp::Catch(MonsterId(monster)))
        }
        [action, monster] if action.eq_ignore_ascii_case("net") => {
            let monster: u32 = monster.parse().map_err(|_| usage())?;
            if monster == 0 {
                return Err(usage());
            }
            Ok(WidgetOp::Net(MonsterId(monster)))
        }
        _ => Err(usage()),
    }
}

#[cfg(feature = "feature-gcg")]
const GCG_USAGE: &str = "gcg week <guest_id...> \
    | gcg level <invokation_level> \
    | gcg deck <char_id,char_id,char_id> [action_card_id...] \
    | gcg duel const|week|world|boss|character|quest|guide <level_id> [config_id] \
    | gcg hp <char_id|card_guid> <hp> \
    | gcg dice <cryo|hydro|pyro|electro|anemo|geo|dendro|omni...> \
    | gcg hand <card_id>";

#[cfg(feature = "feature-gcg")]
#[derive(Debug, PartialEq, Eq)]
enum GcgOp {
    Week(Vec<u32>),
    Level(u32),
    Deck {
        characters: Vec<u32>,
        cards: Vec<u32>,
    },
    Duel {
        level_type: GCGLevelType,
        level_id: u32,
        config_id: Option<u32>,
    },
    /// A character's guid or id, and its new HP.
    Hp {
        card: u32,
        hp: u32,
    },
    /// `GCGDiceSideType` values.
    Dice(Vec<u32>),
    /// An action card id.
    Hand(u32),
}

#[cfg(feature = "feature-gcg")]
fn gcg(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    match gcg_arg(args)? {
        GcgOp::Week(ids) => gcg_week(world, player, uid, &ids),
        GcgOp::Level(level) => gcg_level(world, player, uid, level),
        GcgOp::Deck { characters, cards } => gcg_deck(world, player, uid, &characters, &cards),
        GcgOp::Duel { level_type, level_id, config_id } => {
            gcg_duel(world, player, uid, level_type, level_id, config_id)
        }
        GcgOp::Hp { card, hp } => {
            let hp = GcgGmHp { card, hp, ..GcgGmHp::default() };
            gcg_change(world, player, uid, gcg_gm_req::Change::Hp(hp))
        }
        GcgOp::Dice(faces) => {
            let dice = GcgGmDice { faces, ..GcgGmDice::default() };
            gcg_change(world, player, uid, gcg_gm_req::Change::Dice(dice))
        }
        GcgOp::Hand(card_id) => {
            let hand = GcgGmHand { card_id, ..GcgGmHand::default() };
            gcg_change(world, player, uid, gcg_gm_req::Change::Hand(hand))
        }
    }
}

/// Sends a GM change to the target's running duel, only logging a refusal.
#[cfg(feature = "feature-gcg")]
fn gcg_change(
    world: &mut World,
    player: Entity,
    uid: Uid,
    change: gcg_gm_req::Change,
) -> Result<Vec<String>, String> {
    let active = world
        .get::<open_shen_feature_gcg::model::GcgActiveDuel>(player)
        .ok_or("no card game duel running")?;
    let duel_id = active.duel_id;
    let request = GcgGmReq {
        duel_id,
        verify_code: active.verify_code,
        uid: uid.0,
        change: Some(change),
        ..GcgGmReq::default()
    };

    crate::multi::gcg::gm_duel(world, uid, request);

    Ok(vec![format!(
        "sent the change to duel {duel_id}; a refusal shows in the server log"
    )])
}

/// Pins the weekly guests for a check that cannot wait on the roll, until the next Monday reset.
#[cfg(feature = "feature-gcg")]
fn gcg_week(
    world: &mut World,
    player: Entity,
    uid: Uid,
    ids: &[u32],
) -> Result<Vec<String>, String> {
    let unlocked = open_shen_feature_gcg::tavern::week::pin_guests(world, player, uid, ids)
        .map_err(|error| error.to_string())?;

    let unlocked: Vec<String> = unlocked.iter().map(u32::to_string).collect();
    let unlocked = if unlocked.is_empty() {
        "none".to_owned()
    } else {
        unlocked.join(", ")
    };

    Ok(vec![format!(
        "pinned {} weekly guests, unlocked now: {unlocked}",
        ids.len()
    )])
}

/// Sets the Invokation level, so a weekly guest can be pinned at a lower level's duel.
#[cfg(feature = "feature-gcg")]
fn gcg_level(
    world: &mut World,
    player: Entity,
    uid: Uid,
    level: u32,
) -> Result<Vec<String>, String> {
    if !open_shen_feature_gcg::progress::gm_set_level(world, player, uid, level) {
        return Err(format!("no Invokation level {level}"));
    }

    Ok(vec![format!("Invokation level set to {level}")])
}

#[cfg(feature = "feature-gcg")]
fn gcg_deck(
    world: &mut World,
    player: Entity,
    uid: Uid,
    characters: &[u32],
    cards: &[u32],
) -> Result<Vec<String>, String> {
    let set = open_shen_feature_gcg::deck::gm::set_deck(world, player, uid, characters, cards)
        .map_err(|error| error.to_string())?;

    let cards: Vec<String> = set.cards.iter().map(|card| card.0.to_string()).collect();
    let valid = if set.valid { "valid" } else { "not valid" };

    Ok(vec![format!(
        "deck {} set and active ({valid}), {} cards given: {}",
        set.slot.0,
        set.given,
        cards.join(" ")
    )])
}

/// Starts a duel for a level the tester cannot reach by its cat or board, a boss needing no config.
#[cfg(feature = "feature-gcg")]
fn gcg_duel(
    world: &mut World,
    player: Entity,
    uid: Uid,
    level_type: GCGLevelType,
    level_id: u32,
    config_id: Option<u32>,
) -> Result<Vec<String>, String> {
    use open_shen_feature_gcg::duel::{boss_of_level, start_by_console};

    let config_id = match config_id {
        Some(config_id) => config_id,
        None if level_type == GCGLevelType::BOSS => {
            let data = world.resource::<GameData>().0.clone();
            boss_of_level(data.gcg(), level_id)
                .ok_or_else(|| format!("{level_id} is no boss level"))?
        }
        None => 0,
    };

    start_by_console(world, player, uid, level_type, level_id, config_id);

    Ok(vec![format!(
        "sent the duel start of level {level_id} (config {config_id}); a refusal shows on the client"
    )])
}

#[cfg(feature = "feature-gcg")]
fn gcg_level_type(name: &str) -> Option<GCGLevelType> {
    let level_type = match name.to_ascii_lowercase().as_str() {
        "const" => GCGLevelType::CONST,
        "week" => GCGLevelType::WEEK,
        "world" => GCGLevelType::WORLD,
        "boss" => GCGLevelType::BOSS,
        "character" => GCGLevelType::CHARACTER,
        "quest" => GCGLevelType::QUEST,
        "guide" => GCGLevelType::GUIDE_GROUP,
        _ => return None,
    };
    Some(level_type)
}

#[cfg(feature = "feature-gcg")]
fn gcg_die(name: &str) -> Option<u32> {
    let side = match name.to_ascii_lowercase().as_str() {
        "cryo" => GCGDiceSideType::CRYO,
        "hydro" => GCGDiceSideType::HYDRO,
        "pyro" => GCGDiceSideType::PYRO,
        "electro" => GCGDiceSideType::ELECTRO,
        "anemo" => GCGDiceSideType::ANEMO,
        "geo" => GCGDiceSideType::GEO,
        "dendro" => GCGDiceSideType::DENDRO,
        "omni" => GCGDiceSideType::PAIMON,
        _ => return None,
    };

    u32::try_from(side.0).ok()
}

#[cfg(feature = "feature-gcg")]
fn gcg_arg(args: &[String]) -> Result<GcgOp, String> {
    let usage = || format!("usage: {GCG_USAGE}");
    let ids = |list: &[String]| -> Result<Vec<u32>, String> {
        list.iter()
            .map(|id| id.parse().map_err(|_| usage()))
            .collect()
    };

    let Some((action, rest)) = args.split_first().filter(|(_, rest)| !rest.is_empty()) else {
        return Err(usage());
    };

    if action.eq_ignore_ascii_case("week") {
        return ids(rest).map(GcgOp::Week);
    }

    if action.eq_ignore_ascii_case("level") {
        return match ids(rest)?[..] {
            [level] => Ok(GcgOp::Level(level)),
            _ => Err(usage()),
        };
    }

    if action.eq_ignore_ascii_case("duel") {
        let (level_type, numbers) = rest.split_first().ok_or_else(usage)?;
        let level_type = gcg_level_type(level_type).ok_or_else(usage)?;
        return match ids(numbers)?[..] {
            [level_id] => Ok(GcgOp::Duel { level_type, level_id, config_id: None }),
            [level_id, config_id] => {
                Ok(GcgOp::Duel { level_type, level_id, config_id: Some(config_id) })
            }
            _ => Err(usage()),
        };
    }

    if action.eq_ignore_ascii_case("hp") {
        return match ids(rest)?[..] {
            [card, hp] => Ok(GcgOp::Hp { card, hp }),
            _ => Err(usage()),
        };
    }

    if action.eq_ignore_ascii_case("dice") {
        let faces: Option<Vec<u32>> = rest.iter().map(|name| gcg_die(name)).collect();
        return faces.map(GcgOp::Dice).ok_or_else(usage);
    }

    if action.eq_ignore_ascii_case("hand") {
        return match ids(rest)?[..] {
            [card_id] => Ok(GcgOp::Hand(card_id)),
            _ => Err(usage()),
        };
    }

    if !action.eq_ignore_ascii_case("deck") {
        return Err(usage());
    }

    let (characters, cards) = rest.split_first().ok_or_else(usage)?;
    let characters: Vec<String> = characters.split(',').map(str::to_owned).collect();

    Ok(GcgOp::Deck { characters: ids(&characters)?, cards: ids(cards)? })
}

#[cfg(feature = "feature-home")]
const HOME_USAGE: &str = "home unlock_module <module_id> | home level <trust_rank>";

#[cfg(feature = "feature-home")]
#[derive(Debug, PartialEq, Eq)]
enum HomeOp {
    UnlockModule(open_shen_feature_home::unlock::HomeModuleId),
    Level(u32),
}

/// Unlocks a home module without a module row check, or sets the player's home trust rank.
#[cfg(feature = "feature-home")]
fn home(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_home::unlock::unlock_module;

    match home_arg(args)? {
        HomeOp::UnlockModule(module) => {
            unlock_module(world, player, module, false);
            Ok(vec![format!("unlocked home module {}", module.0)])
        }
        HomeOp::Level(level) => {
            let data = world.resource::<GameData>().0.clone();
            if data.home().levels.get(level).is_none() {
                return Err(format!("no trust rank {level}"));
            }

            let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
            crate::seam::home::set_level_by_gm(world, player, level)
                .map_err(|retcode| format!("trust rank {level} refused: {retcode:?}"))?;

            Ok(vec![format!(
                "trust rank {level} set on {uid}'s copy; an unloaded home is started first, \
                 a failure there is only logged"
            )])
        }
    }
}

#[cfg(feature = "feature-home")]
fn home_arg(args: &[String]) -> Result<HomeOp, String> {
    use open_shen_feature_home::unlock::HomeModuleId;

    let usage = || format!("usage: {HOME_USAGE}");
    let [action, id] = args else {
        return Err(usage());
    };

    let id = id.parse().map_err(|_| usage())?;

    if action.eq_ignore_ascii_case("unlock_module") {
        Ok(HomeOp::UnlockModule(HomeModuleId(id)))
    } else if action.eq_ignore_ascii_case("level") {
        Ok(HomeOp::Level(id))
    } else {
        Err(usage())
    }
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

#[cfg(feature = "world-play")]
const SCENEPLAY_USAGE: &str = "sceneplay open <play_id> | sceneplay close <play_id> | \
     sceneplay battle <play_id> <1 direct | 2 lose | 3 win | 4 <progress>>";

#[cfg(feature = "world-play")]
#[derive(Debug, PartialEq, Eq)]
enum ScenePlayAction {
    Open(u32),
    Close(u32),
    Battle(u32, crate::seam::play::scene::GmBattle),
}

/// Opens or closes a scene play, or settles its battle.
///
/// `open` creates, activates and opens it in one go.
#[cfg(feature = "world-play")]
fn scene_play(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use crate::seam::play::scene::{OpenEvent, battle_by_gm, close_by_gm, open_by_gm};

    let line = match scene_play_arg(args)? {
        ScenePlayAction::Open(play_id) => match open_by_gm(world, player, play_id)? {
            OpenEvent::Raised => format!("opened scene play {play_id}"),
            OpenEvent::Deferred => format!(
                "opened scene play {play_id}; its open event waits for the main world scene"
            ),
        },
        ScenePlayAction::Close(play_id) => {
            close_by_gm(world, player, play_id)?;
            format!("closed scene play {play_id}")
        }
        ScenePlayAction::Battle(play_id, op) => {
            battle_by_gm(world, player, play_id, op)?;
            format!("scene play {play_id} battle: {op:?}")
        }
    };

    Ok(vec![line])
}

#[cfg(feature = "world-play")]
fn scene_play_arg(args: &[String]) -> Result<ScenePlayAction, String> {
    use crate::seam::play::scene::GmBattle;

    let usage = || format!("usage: {SCENEPLAY_USAGE}");
    let Some((action, rest)) = args.split_first() else {
        return Err(usage());
    };

    if rest.is_empty() || rest.len() > 3 {
        return Err(usage());
    }

    let mut reader = ArgReader::new(rest);
    let play_id = reader.u32("play_id").map_err(|error| error.to_string())?;
    let numbers: Vec<&str> = rest[1..].iter().map(String::as_str).collect();

    let action = match (action.to_ascii_lowercase().as_str(), numbers.as_slice()) {
        ("open", []) => ScenePlayAction::Open(play_id),
        ("close", []) => ScenePlayAction::Close(play_id),
        ("battle", ["1"]) => ScenePlayAction::Battle(play_id, GmBattle::Direct),
        ("battle", ["2"]) => ScenePlayAction::Battle(play_id, GmBattle::Lose),
        ("battle", ["3"]) => ScenePlayAction::Battle(play_id, GmBattle::Win),
        ("battle", ["4", progress]) => {
            let progress = progress.parse().map_err(|_| usage())?;
            ScenePlayAction::Battle(play_id, GmBattle::Progress(progress))
        }
        _ => return Err(usage()),
    };

    Ok(action)
}

#[cfg(feature = "world-play")]
const MPPLAY_USAGE: &str =
    "mpplay open <play_id> | mpplay close <play_id> | mpplay clear | mpplay match <play_id>";

#[cfg(feature = "world-play")]
#[derive(Debug, PartialEq, Eq)]
enum MpPlayAction {
    Open(u32),
    Close(u32),
    Clear,
    Match(u32),
}

/// Opens or closes an mp play, clears every one, or forces a match.
#[cfg(feature = "world-play")]
fn mp_play(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_feature_match::play::mp_battle::force_match_by_gm;

    use crate::seam::play::mp::{close, open};
    use crate::seam::play::mp_battle::clear_by_gm;

    let line = match mp_play_arg(args)? {
        MpPlayAction::Open(play_id) => {
            open(world, player, play_id)?;
            format!("opened mp play {play_id}")
        }
        MpPlayAction::Close(play_id) => {
            close(world, player, play_id)?;
            format!("closed mp play {play_id}")
        }
        MpPlayAction::Clear => {
            clear_by_gm(world, player);
            "cleared every mp play".to_owned()
        }
        MpPlayAction::Match(play_id) => {
            let retcode = force_match_by_gm(world, player, play_id);
            if !retcode.is_success() {
                return Err(format!(
                    "mp play {play_id} did not match: retcode {}",
                    retcode.0
                ));
            }
            format!("matching mp play {play_id}")
        }
    };

    Ok(vec![line])
}

#[cfg(feature = "world-play")]
fn mp_play_arg(args: &[String]) -> Result<MpPlayAction, String> {
    let usage = || format!("usage: {MPPLAY_USAGE}");
    let (action, rest) = args.split_first().ok_or_else(usage)?;
    let action = action.to_ascii_lowercase();
    if action == "clear" && rest.is_empty() {
        return Ok(MpPlayAction::Clear);
    }

    let [play_id] = rest else {
        return Err(usage());
    };

    let play_id = ArgReader::new(std::slice::from_ref(play_id))
        .u32("play_id")
        .map_err(|error| error.to_string())?;

    match action.as_str() {
        "open" => Ok(MpPlayAction::Open(play_id)),
        "close" => Ok(MpPlayAction::Close(play_id)),
        "match" => Ok(MpPlayAction::Match(play_id)),
        _ => Err(usage()),
    }
}

#[cfg(feature = "world-play")]
const GALLERY_USAGE: &str = "gallery start <gallery_id> | gallery stop <gallery_id>";

#[cfg(feature = "world-play")]
#[derive(Debug, PartialEq, Eq)]
enum GalleryAction {
    Start(u32),
    Stop(u32),
}

/// Starts or stops a gallery in the player's scene.
///
/// `start` initialises and starts it in one go.
#[cfg(feature = "world-play")]
fn gallery(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    use open_shen_world_play::{GalleryId, StopReason, gallery};

    let action = gallery_arg(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;

    let line = match action {
        GalleryAction::Start(id) => {
            gallery::start(world, scene, GalleryId(id)).map_err(|error| error.to_string())?;
            format!("started gallery {id}")
        }
        GalleryAction::Stop(id) => {
            let held = gallery::find(world, scene, GalleryId(id))
                .ok_or_else(|| format!("gallery {id} is not running in the player's scene"))?;
            gallery::stop(world, held, StopReason::None, false);
            format!("stopped gallery {id}")
        }
    };

    Ok(vec![line])
}

#[cfg(feature = "world-play")]
fn gallery_arg(args: &[String]) -> Result<GalleryAction, String> {
    let usage = || format!("usage: {GALLERY_USAGE}");
    let [action, id] = args else {
        return Err(usage());
    };

    let mut reader = ArgReader::new(std::slice::from_ref(id));
    let id = reader
        .u32("gallery_id")
        .map_err(|error| error.to_string())?;

    match action.to_ascii_lowercase().as_str() {
        "start" => Ok(GalleryAction::Start(id)),
        "stop" => Ok(GalleryAction::Stop(id)),
        _ => Err(usage()),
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

fn op(op: admin_op::Op) -> AdminOp {
    AdminOp { op: Some(op), ..AdminOp::default() }
}

fn give(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let item = args.id("item_id", NameKind::Item, names)?;
    let count = args.opt_u32("count", 1, GIVE_COUNT)?;
    let line = ItemCount { item: ItemId(item), count };

    Ok(op(admin_op::Op::GrantItems(GrantItemsOp {
        items: vec![line.into()],
        ..GrantItemsOp::default()
    })))
}

/// Scene 0 travels as "the current scene".
fn teleport(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let (x, y, z) = (args.f32("x")?, args.f32("y")?, args.f32("z")?);
    let scene_id = match args.has_more() {
        true => args.id("scene_id", NameKind::Scene, names)?,
        false => 0,
    };

    Ok(op(admin_op::Op::Teleport(TeleportOp {
        scene_id,
        x,
        y,
        z,
        ..TeleportOp::default()
    })))
}

/// A gadget has no level or affixes, so level 0 travels for it.
fn spawn(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let ahead_m = args.option_u32("ahead")?.unwrap_or_default();
    if !SPAWN_AHEAD_M.contains(&ahead_m) {
        return Err(ArgError::OutOfRange {
            what: "ahead",
            min: i64::from(*SPAWN_AHEAD_M.start()),
            max: i64::from(*SPAWN_AHEAD_M.end()),
        });
    }

    let (kind, name_kind, what) = match args.word("monster or gadget")? {
        "monster" => (SpawnKind::MONSTER, NameKind::Monster, "monster_id"),
        "gadget" => (SpawnKind::GADGET, NameKind::Gadget, "gadget_id"),
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };

    let id = args.id(what, name_kind, names)?;
    let count = args.opt_u32("count", 1, SPAWN_COUNT)?;
    let level = match kind {
        SpawnKind::MONSTER => args.opt_u32("level", 1, MONSTER_LEVEL)?,
        _ => 0,
    };

    let mut affixes = Vec::new();
    while kind == SpawnKind::MONSTER && args.has_more() {
        affixes.push(args.u32("affix_id")?);
    }

    Ok(op(admin_op::Op::Spawn(SpawnOp {
        kind,
        id,
        count,
        level,
        affixes,
        ahead_m,
        ..SpawnOp::default()
    })))
}

fn prop(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let name = args.word("prop_name")?;
    let bare = strip_prefix_ignoring_case(name, PROP_PREFIX);
    let prop = PlayerProp::from_name(bare)
        .ok_or_else(|| ArgError::UnknownName { what: "prop", name: name.to_owned() })?;
    let value = args.i64("value")?;

    Ok(op(admin_op::Op::SetProp(SetPropOp {
        prop: prop.name().to_owned(),
        value,
        ..SetPropOp::default()
    })))
}

fn godmode(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let on = match args.word("on or off")? {
        "on" => true,
        "off" => false,
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };

    Ok(op(admin_op::Op::Godmode(GodmodeOp {
        on,
        ..GodmodeOp::default()
    })))
}

/// `--force` skips the startability gate, so it means nothing past `accept`.
fn quest(args: &mut ArgReader<'_>, names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let force = args.flag("force");
    let action = match args.word("accept, finish, clear or finish-parent")? {
        "accept" => QuestAction::ACCEPT,
        "finish" | "clear" | "finish-parent" if force => {
            return Err(ArgError::TrailingArgs("--force".to_owned()));
        }
        "finish" => QuestAction::FINISH,
        "clear" => QuestAction::CLEAR,
        "finish-parent" => QuestAction::FINISH_PARENT,
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };

    let quest_id = match action {
        QuestAction::CLEAR | QuestAction::FINISH_PARENT => {
            args.id("main_id", NameKind::Quest, names)?
        }
        _ => args.quest(action, names)?,
    };

    Ok(op(admin_op::Op::Quest(QuestOp {
        action,
        quest_id,
        force,
        ..QuestOp::default()
    })))
}

fn recharge(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let kind = match args.word("mcoin, card or battle-pass")? {
        "mcoin" => ProductKind::MCOIN,
        "card" => ProductKind::CARD,
        "battle-pass" => ProductKind::BATTLE_PASS,
        other => return Err(ArgError::UnknownChoice(other.to_owned())),
    };

    let config_id = match kind {
        ProductKind::BATTLE_PASS => 0,
        _ => args.u32("config_id")?,
    };

    Ok(op(admin_op::Op::GrantProduct(GrantProductOp {
        kind,
        config_id,
        ..GrantProductOp::default()
    })))
}

fn heal(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    Ok(op(admin_op::Op::Heal(HealOp::default())))
}

fn unlock_map(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    Ok(op(admin_op::Op::UnlockMap(UnlockMapOp::default())))
}

fn kick(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    Ok(op(admin_op::Op::Kick(KickOp::default())))
}

fn online_count(_: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    Ok(op(admin_op::Op::OnlineCount(OnlineCountOp::default())))
}

/// The rest of the line is the text, its words joined by one space.
fn announce(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let seconds = within("seconds", args.u32("seconds")?, ANNOUNCE_SECONDS)?;
    let text = args.rest().join(" ");
    let length = text.chars().count();
    if length == 0 {
        return Err(ArgError::Missing("text"));
    }

    within("text length", length, ANNOUNCE_CHARS)?;

    Ok(op(admin_op::Op::Announce(AnnounceOp {
        text,
        seconds,
        ..AnnounceOp::default()
    })))
}

/// Attachments are ids only (`202:1000`), and the sender is left blank as the CLI leaves it.
fn mail(args: &mut ArgReader<'_>, _: &Names<'_>) -> Result<AdminOp, ArgError> {
    let item_limit_type = args.option_u32("item-limit-type")?.unwrap_or_default();
    let title = args.word("title")?.to_owned();
    let content = args.word("body")?.to_owned();
    let attachments = args.rest();
    within("attachments", attachments.len(), MAIL_ATTACHMENTS)?;

    let mut items = Vec::with_capacity(attachments.len());
    for word in attachments {
        items.push(attachment(word)?.into());
    }

    Ok(op(admin_op::Op::SendMail(SendMailOp {
        title,
        content,
        items,
        item_limit_type,
        ..SendMailOp::default()
    })))
}

fn attachment(word: &str) -> Result<ItemCount, ArgError> {
    let not_a_number = |what, got: &str| ArgError::NotANumber { what, got: got.to_owned() };
    let (item, count) = word
        .split_once(':')
        .ok_or_else(|| not_a_number("item_id:count", word))?;
    let item = item.parse().map_err(|_| not_a_number("item_id", item))?;
    let count = count.parse().map_err(|_| not_a_number("count", count))?;

    Ok(ItemCount {
        item: ItemId(item),
        count: within("count", count, GIVE_COUNT)?,
    })
}

/// The sets travel as typed, and the router parses them and refuses one that does not.
fn permission(args: &mut ArgReader<'_>) -> Result<AccountCall, ArgError> {
    match args.word("set or replace")? {
        "set" => {
            let account_id = args.u32("account_id")?;
            let permissions = args.word("permissions")?.to_owned();

            Ok(AccountCall::Set(SetPermissionsReq {
                account_id,
                permissions,
                ..SetPermissionsReq::default()
            }))
        }
        "replace" => {
            let from = args.word("from")?.to_owned();
            let to = args.word("to")?.to_owned();

            Ok(AccountCall::Replace(ReplacePermissionsReq {
                from,
                to,
                ..ReplacePermissionsReq::default()
            }))
        }
        other => Err(ArgError::UnknownChoice(other.to_owned())),
    }
}

fn within<T>(what: &'static str, value: T, range: RangeInclusive<T>) -> Result<T, ArgError>
where
    T: Copy + PartialOrd + TryInto<i64>,
{
    if range.contains(&value) {
        return Ok(value);
    }

    let bound = |end: T| end.try_into().unwrap_or(i64::MAX);
    Err(ArgError::OutOfRange {
        what,
        min: bound(*range.start()),
        max: bound(*range.end()),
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
        Area, Lang, NameIndex, NameRow, PackDir, QuestTables, ResourcePack, ResourcesConfig,
    };
    use open_shen_types::{Uid, UnixMillis};

    use super::*;
    use crate::coop::availability::QuestBlockUnlocked;
    use crate::runtime::testing::copy_dir;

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

    fn parse(parser: super::OpParser, line: &str) -> Result<admin_op::Op, ArgError> {
        let (index, quests) = (index(), QuestTables::default());
        let names = Names { index: &index, lang: Lang::En, quests: &quests };
        let words = super::args::tokenize(line).unwrap();
        let mut args = ArgReader::new(&words);
        let parsed = parser(&mut args, &names)?;
        args.finish()?;

        Ok(parsed.op.unwrap())
    }

    fn grant(item: u32, count: u32) -> admin_op::Op {
        admin_op::Op::GrantItems(GrantItemsOp {
            items: vec![ItemCount { item: ItemId(item), count }.into()],
            ..GrantItemsOp::default()
        })
    }

    #[test]
    fn give_parses_into_a_grant_of_one_item() {
        assert_eq!(parse(give, "202 1000"), Ok(grant(202, 1000)));
        assert_eq!(parse(give, "202"), Ok(grant(202, 1)));
        assert_eq!(
            parse(give, r#""mystic enhancement ore" 10"#),
            Ok(grant(104013, 10))
        );
        let over = parse(give, "202 1000001");
        assert!(matches!(over, Err(ArgError::OutOfRange { .. })), "{over:?}");
        assert_eq!(parse(give, ""), Err(ArgError::Missing("item_id")));
    }

    #[test]
    fn tp_parses_a_position_and_an_optional_scene() {
        let teleport_to = |scene_id, x, y, z| {
            admin_op::Op::Teleport(TeleportOp { scene_id, x, y, z, ..TeleportOp::default() })
        };

        assert_eq!(
            parse(teleport, "2000 250 -1000"),
            Ok(teleport_to(0, 2000.0, 250.0, -1000.0))
        );
        assert_eq!(
            parse(teleport, "1.5 2 3 bigworld"),
            Ok(teleport_to(3, 1.5, 2.0, 3.0))
        );
        let infinite = parse(teleport, "inf 0 0");
        assert!(matches!(infinite, Err(ArgError::NotANumber { .. })));
    }

    #[test]
    fn spawn_parses_monsters_with_a_level_and_gadgets_without() {
        let spawn_of = |kind, id, count, level| {
            admin_op::Op::Spawn(SpawnOp { kind, id, count, level, ..SpawnOp::default() })
        };

        assert_eq!(
            parse(spawn, "monster hilichurl 3 20"),
            Ok(spawn_of(SpawnKind::MONSTER, 21010101, 3, 20))
        );
        assert_eq!(
            parse(spawn, "monster 21010101"),
            Ok(spawn_of(SpawnKind::MONSTER, 21010101, 1, 1))
        );
        assert_eq!(
            parse(spawn, "gadget chest 2"),
            Ok(spawn_of(SpawnKind::GADGET, 70211101, 2, 0))
        );
        assert_eq!(
            parse(spawn, "gadget 70211101 2 5"),
            Err(ArgError::TrailingArgs("5".to_owned()))
        );
        assert_eq!(
            parse(spawn, "npc 1"),
            Err(ArgError::UnknownChoice("npc".to_owned()))
        );
        let crowd = parse(spawn, "monster 21010101 51");
        assert!(matches!(crowd, Err(ArgError::OutOfRange { .. })));
        let ahead = parse(spawn, "monster 28010101 --ahead 5 2");
        let ahead_of = |op| match op {
            Ok(admin_op::Op::Spawn(spawn)) => Some((spawn.count, spawn.ahead_m)),
            _ => None,
        };

        assert_eq!(ahead_of(ahead), Some((2, 5)));
        let far = parse(spawn, "gadget 70211101 --ahead 101");
        assert!(matches!(far, Err(ArgError::OutOfRange { .. })));
    }

    #[test]
    fn spawn_monster_takes_every_word_after_the_level_as_an_affix() {
        let with_affixes = admin_op::Op::Spawn(SpawnOp {
            kind: SpawnKind::MONSTER,
            id: 21010101,
            count: 1,
            level: 1,
            affixes: vec![8005, 4297],
            ..SpawnOp::default()
        });
        assert_eq!(
            parse(spawn, "monster hilichurl 1 1 8005 4297"),
            Ok(with_affixes)
        );
        let named = parse(spawn, "monster 21010101 1 1 fire");
        assert!(matches!(named, Err(ArgError::NotANumber { .. })));
    }

    #[test]
    fn prop_takes_the_name_with_or_without_its_prefix() {
        let level = |value| {
            admin_op::Op::SetProp(SetPropOp {
                prop: "PLAYER_LEVEL".to_owned(),
                value,
                ..SetPropOp::default()
            })
        };

        assert_eq!(parse(prop, "player_level 60"), Ok(level(60)));
        assert_eq!(parse(prop, "PROP_PLAYER_LEVEL 60"), Ok(level(60)));
        assert_eq!(parse(prop, "prop_player_level -5"), Ok(level(-5)));
        assert_eq!(
            parse(prop, "player_height 60"),
            Err(ArgError::UnknownName { what: "prop", name: "player_height".to_owned() })
        );
    }

    #[test]
    fn prop_parses_currency_and_stamina_props_too() {
        let set = |prop: &str, value| {
            admin_op::Op::SetProp(SetPropOp {
                prop: prop.to_owned(),
                value,
                ..SetPropOp::default()
            })
        };
        assert_eq!(
            parse(prop, "player_scoin 1000000"),
            Ok(set("PLAYER_SCOIN", 1_000_000))
        );
        assert_eq!(
            parse(prop, "cur_persist_stamina 100"),
            Ok(set("CUR_PERSIST_STAMINA", 100))
        );
    }

    #[test]
    fn godmode_parses_on_and_off_only() {
        let toggle = |on| admin_op::Op::Godmode(GodmodeOp { on, ..GodmodeOp::default() });
        assert_eq!(parse(godmode, "on"), Ok(toggle(true)));
        assert_eq!(parse(godmode, "off"), Ok(toggle(false)));
        assert_eq!(parse(godmode, ""), Err(ArgError::Missing("on or off")));
        assert_eq!(
            parse(godmode, "maybe"),
            Err(ArgError::UnknownChoice("maybe".to_owned()))
        );
        assert_eq!(
            parse(godmode, "on off"),
            Err(ArgError::TrailingArgs("off".to_owned()))
        );
    }

    #[test]
    fn quest_parses_accept_and_finish_with_force_for_accept_only() {
        let quest_op = |action, quest_id, force| {
            admin_op::Op::Quest(QuestOp { action, quest_id, force, ..QuestOp::default() })
        };

        let accept = |force| quest_op(QuestAction::ACCEPT, 35501, force);
        assert_eq!(parse(quest, "accept 35501"), Ok(accept(false)));
        assert_eq!(parse(quest, "accept 35501 --force"), Ok(accept(true)));
        assert_eq!(parse(quest, "--force accept 35501"), Ok(accept(true)));
        assert_eq!(
            parse(quest, "finish 35104"),
            Ok(quest_op(QuestAction::FINISH, 35104, false))
        );
        assert_eq!(
            parse(quest, "finish 35104 --force"),
            Err(ArgError::TrailingArgs("--force".to_owned()))
        );
        assert_eq!(
            parse(quest, "abandon 35104"),
            Err(ArgError::UnknownChoice("abandon".to_owned()))
        );
        assert_eq!(
            parse(quest, "clear 357"),
            Ok(quest_op(QuestAction::CLEAR, 357, false))
        );
        assert_eq!(
            parse(quest, "clear 357 --force"),
            Err(ArgError::TrailingArgs("--force".to_owned()))
        );
        assert_eq!(parse(quest, "clear"), Err(ArgError::Missing("main_id")));
        assert_eq!(
            parse(quest, "finish-parent 70666"),
            Ok(quest_op(QuestAction::FINISH_PARENT, 70666, false))
        );
        assert_eq!(
            parse(quest, "finish-parent 70666 --force"),
            Err(ArgError::TrailingArgs("--force".to_owned()))
        );
        let missing = ArgError::Missing("accept, finish, clear or finish-parent");
        assert_eq!(parse(quest, ""), Err(missing));
        assert_eq!(parse(quest, "accept"), Err(ArgError::Missing("quest_id")));
    }

    #[test]
    fn recharge_parses_into_a_product_grant() {
        let product = |kind, config_id| {
            admin_op::Op::GrantProduct(GrantProductOp {
                kind,
                config_id,
                ..GrantProductOp::default()
            })
        };

        assert_eq!(
            parse(recharge, "mcoin 1"),
            Ok(product(ProductKind::MCOIN, 1))
        );
        assert_eq!(
            parse(recharge, "card 101"),
            Ok(product(ProductKind::CARD, 101))
        );
        assert_eq!(
            parse(recharge, "battle-pass"),
            Ok(product(ProductKind::BATTLE_PASS, 0))
        );
        assert_eq!(
            parse(recharge, "battle-pass 1"),
            Err(ArgError::TrailingArgs("1".to_owned()))
        );
        assert_eq!(
            parse(recharge, "pass 1"),
            Err(ArgError::UnknownChoice("pass".to_owned()))
        );
        let missing = ArgError::Missing("mcoin, card or battle-pass");
        assert_eq!(parse(recharge, ""), Err(missing));
        assert_eq!(parse(recharge, "card"), Err(ArgError::Missing("config_id")));
        assert_eq!(
            parse(recharge, "card 101 2"),
            Err(ArgError::TrailingArgs("2".to_owned()))
        );
    }

    #[test]
    fn heal_takes_no_arguments() {
        assert_eq!(parse(heal, ""), Ok(admin_op::Op::Heal(HealOp::default())));
        assert_eq!(
            parse(heal, "all"),
            Err(ArgError::TrailingArgs("all".to_owned()))
        );
    }

    #[test]
    fn unlockmap_kick_and_list_take_no_arguments() {
        assert_eq!(
            parse(unlock_map, ""),
            Ok(admin_op::Op::UnlockMap(UnlockMapOp::default()))
        );
        assert_eq!(parse(kick, ""), Ok(admin_op::Op::Kick(KickOp::default())));
        assert_eq!(
            parse(online_count, ""),
            Ok(admin_op::Op::OnlineCount(OnlineCountOp::default()))
        );
        assert_eq!(
            parse(kick, "now"),
            Err(ArgError::TrailingArgs("now".to_owned()))
        );
    }

    #[test]
    fn announce_joins_its_text_and_bounds_the_seconds_and_length() {
        let banner = |seconds, text: &str| {
            admin_op::Op::Announce(AnnounceOp {
                text: text.to_owned(),
                seconds,
                ..AnnounceOp::default()
            })
        };

        let seconds = Err(ArgError::OutOfRange { what: "seconds", min: 1, max: 3600 });
        let length = Err(ArgError::OutOfRange { what: "text length", min: 1, max: 500 });

        assert_eq!(
            parse(announce, "30 Restart in five minutes"),
            Ok(banner(30, "Restart in five minutes"))
        );
        assert_eq!(
            parse(announce, r#"3600 "two  spaces""#),
            Ok(banner(3600, "two  spaces"))
        );
        assert_eq!(parse(announce, "0 hi"), seconds);
        assert_eq!(parse(announce, "3601 hi"), seconds);
        assert_eq!(parse(announce, "30"), Err(ArgError::Missing("text")));
        let longest = "a".repeat(500);
        assert_eq!(
            parse(announce, &format!("30 {longest}")),
            Ok(banner(30, &longest))
        );
        assert_eq!(parse(announce, &format!("30 {longest}a")), length);
    }

    #[test]
    fn mail_attachments_parse_as_item_and_count_pairs() {
        let item = |item, count| ItemCount { item: ItemId(item), count };
        let sent = |items: Vec<ItemCount>| {
            admin_op::Op::SendMail(SendMailOp {
                title: "Hello".to_owned(),
                content: "Welcome back".to_owned(),
                items: items.into_iter().map(Into::into).collect(),
                ..SendMailOp::default()
            })
        };

        let not_a_number =
            |what, got: &str| Err(ArgError::NotANumber { what, got: got.to_owned() });

        assert_eq!(
            parse(mail, r#"Hello "Welcome back" 202:1000 104013:5"#),
            Ok(sent(vec![item(202, 1000), item(104013, 5)]))
        );
        assert_eq!(parse(mail, r#"Hello "Welcome back""#), Ok(sent(vec![])));
        assert_eq!(parse(mail, "t b 202"), not_a_number("item_id:count", "202"));
        assert_eq!(parse(mail, "t b ore:1"), not_a_number("item_id", "ore"));
        assert_eq!(parse(mail, "t b 202:x"), not_a_number("count", "x"));
        let zero = parse(mail, "t b 202:0");
        assert!(matches!(zero, Err(ArgError::OutOfRange { .. })), "{zero:?}");
        let eleven = format!("t b {}", ["202:1"; 11].join(" "));
        assert_eq!(
            parse(mail, &eleven),
            Err(ArgError::OutOfRange { what: "attachments", min: 0, max: 10 })
        );
        assert_eq!(parse(mail, "t"), Err(ArgError::Missing("body")));
    }

    #[test]
    fn mail_takes_an_item_limit_type_wherever_it_stands() {
        let sent = |item_limit_type| {
            Ok(admin_op::Op::SendMail(SendMailOp {
                title: "t".to_owned(),
                content: "b".to_owned(),
                items: vec![ItemCount { item: ItemId(204), count: 300 }.into()],
                item_limit_type,
                ..SendMailOp::default()
            }))
        };

        assert_eq!(parse(mail, "t b 204:300"), sent(0));
        assert_eq!(parse(mail, "--item-limit-type 7 t b 204:300"), sent(7));
        assert_eq!(parse(mail, "t b 204:300 --item-limit-type 7"), sent(7));
        assert_eq!(
            parse(mail, "t b --item-limit-type"),
            Err(ArgError::Missing("item-limit-type"))
        );
    }

    fn account(line: &str) -> Result<AccountCall, ArgError> {
        let words = super::args::tokenize(line).unwrap();
        let mut args = ArgReader::new(&words);
        let call = permission(&mut args)?;
        args.finish()?;

        Ok(call)
    }

    #[test]
    fn permission_set_parses_into_an_account_call() {
        let set = AccountCall::Set(SetPermissionsReq {
            account_id: 7,
            permissions: "command.*,-command.give.others".to_owned(),
            ..SetPermissionsReq::default()
        });

        let replace = AccountCall::Replace(ReplacePermissionsReq {
            from: String::new(),
            to: "command.give".to_owned(),
            ..ReplacePermissionsReq::default()
        });

        assert_eq!(account("set 7 command.*,-command.give.others"), Ok(set));
        assert_eq!(account(r#"replace "" command.give"#), Ok(replace));
        assert_eq!(
            account("grant 7 command.give"),
            Err(ArgError::UnknownChoice("grant".to_owned()))
        );
        let seven = account("set seven command.give");
        assert!(
            matches!(seven, Err(ArgError::NotANumber { .. })),
            "{seven:?}"
        );
        assert_eq!(account("set 7"), Err(ArgError::Missing("permissions")));
        assert_eq!(
            account("set 7 command.give command.tp"),
            Err(ArgError::TrailingArgs("command.tp".to_owned()))
        );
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

    #[cfg(feature = "world-play")]
    #[test]
    fn mpplay_parses_open_close_clear_and_match_and_refuses_a_bad_line() {
        let parse = |line: &str| mp_play_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("open 1"), Ok(MpPlayAction::Open(1)));
        assert_eq!(parse("CLOSE 1"), Ok(MpPlayAction::Close(1)));
        assert_eq!(parse("clear"), Ok(MpPlayAction::Clear));
        assert_eq!(parse("match 1"), Ok(MpPlayAction::Match(1)));
        let usage = Err(format!("usage: {MPPLAY_USAGE}"));
        for refused in ["", "open", "open 1 2", "clear 1", "match", "jump 1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("open x").is_err());
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn sceneplay_parses_each_action_and_refuses_a_bad_line() {
        use crate::seam::play::scene::GmBattle;

        let parse = |line: &str| scene_play_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("open 2"), Ok(ScenePlayAction::Open(2)));
        assert_eq!(parse("CLOSE 2"), Ok(ScenePlayAction::Close(2)));
        assert_eq!(
            parse("battle 2 1"),
            Ok(ScenePlayAction::Battle(2, GmBattle::Direct))
        );
        assert_eq!(
            parse("battle 2 2"),
            Ok(ScenePlayAction::Battle(2, GmBattle::Lose))
        );
        assert_eq!(
            parse("battle 2 3"),
            Ok(ScenePlayAction::Battle(2, GmBattle::Win))
        );
        assert_eq!(
            parse("battle 2 4 300"),
            Ok(ScenePlayAction::Battle(2, GmBattle::Progress(300)))
        );
        let usage = Err(format!("usage: {SCENEPLAY_USAGE}"));
        for refused in [
            "",
            "open",
            "open 2 3",
            "battle 2",
            "battle 2 5",
            "battle 2 4",
            "battle 2 1 9",
            "create 2",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("open x").is_err());
    }

    #[cfg(feature = "world-play")]
    #[test]
    fn gallery_parses_start_and_stop_and_refuses_a_bad_line() {
        let parse = |line: &str| gallery_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("start 89305"), Ok(GalleryAction::Start(89_305)));
        assert_eq!(parse("STOP 89305"), Ok(GalleryAction::Stop(89_305)));
        let usage = Err(format!("usage: {GALLERY_USAGE}"));
        for refused in ["", "start", "stop", "start 1 2", "init 1", "89305"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }

        assert!(parse("start x").is_err());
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

    #[cfg(feature = "feature-widget")]
    #[test]
    fn widget_takes_clearcd_or_catch_or_net_and_one_monster_id() {
        let parse = |line: &str| widget_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("clearcd"), Ok(WidgetOp::ClearCooldowns));
        assert_eq!(parse("CLEARCD"), Ok(WidgetOp::ClearCooldowns));
        let caught = Ok(WidgetOp::Catch(MonsterId(28021403)));
        assert_eq!(parse("catch 28021403"), caught);
        assert_eq!(parse("Catch 28021403"), caught);
        let net = Ok(WidgetOp::Net(MonsterId(28050101)));
        assert_eq!(parse("net 28050101"), net);
        assert_eq!(parse("NET 28050101"), net);
        let usage = Err(format!("usage: {WIDGET_USAGE}"));
        for refused in [
            "",
            "clear",
            "clearcd 1",
            "catch",
            "catch x",
            "catch 0",
            "catch 1 2",
            "net",
            "net 0",
            "net 1 2",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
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
        let (index, quests) = (index(), QuestTables::default());
        let names = Names { index: &index, lang: Lang::En, quests: &quests };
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

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_takes_week_and_one_or_more_guest_ids() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("week 268"), Ok(GcgOp::Week(vec![268])));
        assert_eq!(parse("WEEK 268 256"), Ok(GcgOp::Week(vec![268, 256])));
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in ["", "week", "guests 268", "week x", "week 268 -1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_level_takes_one_level() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("level 1"), Ok(GcgOp::Level(1)));
        assert_eq!(parse("LEVEL 10"), Ok(GcgOp::Level(10)));
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in ["level", "level x", "level -1", "level 1 2"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-exploration")]
    #[test]
    fn areaexplore_takes_an_area_and_points_or_a_percent() {
        use open_shen_feature_exploration::city::explore::GmExplore;

        let parse = |line: &str| area_explore_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("32 120"), Ok((32, GmExplore::Points(120))));
        assert_eq!(parse("32 10%"), Ok((32, GmExplore::Percent(10))));
        let usage = Err(format!("usage: {AREA_EXPLORE_USAGE}"));
        for refused in ["", "32", "32 x", "32 %", "32 10%%", "x 10", "32 10 1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_duel_takes_a_level_type_a_level_and_an_optional_config() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());
        let duel =
            |level_type, level_id, config_id| Ok(GcgOp::Duel { level_type, level_id, config_id });

        assert_eq!(
            parse("duel boss 220101"),
            duel(GCGLevelType::BOSS, 220101, None)
        );
        assert_eq!(
            parse("DUEL World 11001 3"),
            duel(GCGLevelType::WORLD, 11001, Some(3))
        );
        assert_eq!(
            parse("duel guide 0 7066505"),
            duel(GCGLevelType::GUIDE_GROUP, 0, Some(7066505))
        );
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in [
            "duel",
            "duel boss",
            "duel arena 1",
            "duel boss x",
            "duel boss 1 2 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_hp_takes_a_character_and_an_hp_and_gcg_dice_takes_element_names() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("hp 1101 0"), Ok(GcgOp::Hp { card: 1101, hp: 0 }));
        assert_eq!(parse("HP 7 12"), Ok(GcgOp::Hp { card: 7, hp: 12 }));
        assert_eq!(
            parse("dice pyro Omni ELECTRO dendro anemo"),
            Ok(GcgOp::Dice(vec![3, 8, 4, 6, 7]))
        );
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in [
            "hp",
            "hp 1101",
            "hp 1101 x",
            "hp 1101 1 2",
            "dice",
            "dice fire",
            "dice 3",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_hand_takes_one_card_id() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(parse("hand 322033"), Ok(GcgOp::Hand(322033)));
        assert_eq!(parse("HAND 311101"), Ok(GcgOp::Hand(311101)));
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in ["hand", "hand x", "hand 322033 322033"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-gcg")]
    #[test]
    fn gcg_deck_takes_comma_separated_characters_then_action_cards() {
        let parse = |line: &str| gcg_arg(&super::args::tokenize(line).unwrap());
        let deck = |characters: &[u32], cards: &[u32]| {
            Ok(GcgOp::Deck {
                characters: characters.to_vec(),
                cards: cards.to_vec(),
            })
        };

        assert_eq!(parse("deck 1101,1201,1301"), deck(&[1101, 1201, 1301], &[]));
        assert_eq!(
            parse("DECK 1101,1201,1301 311101 311101"),
            deck(&[1101, 1201, 1301], &[311101, 311101])
        );
        let usage = Err(format!("usage: {GCG_USAGE}"));
        for refused in [
            "deck",
            "deck 1101,,1301",
            "deck 1101,x 311101",
            "deck 1101 y",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[cfg(feature = "feature-home")]
    #[test]
    fn home_takes_unlock_module_and_an_id_or_level_and_a_rank() {
        use open_shen_feature_home::unlock::HomeModuleId;

        let parse = |line: &str| home_arg(&super::args::tokenize(line).unwrap());

        assert_eq!(
            parse("unlock_module 1"),
            Ok(HomeOp::UnlockModule(HomeModuleId(1)))
        );
        assert_eq!(
            parse("UNLOCK_MODULE 4"),
            Ok(HomeOp::UnlockModule(HomeModuleId(4)))
        );
        assert_eq!(parse("level 10"), Ok(HomeOp::Level(10)));
        assert_eq!(parse("LEVEL 9"), Ok(HomeOp::Level(9)));
        let usage = Err(format!("usage: {HOME_USAGE}"));
        for refused in [
            "",
            "unlock_module",
            "realm 1",
            "unlock_module x",
            "unlock_module 1 2",
            "level",
            "level x",
            "level 9 10",
        ] {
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

    #[cfg(feature = "feature-exploration")]
    #[test]
    fn grouplink_acts_only_in_the_targets_own_world() {
        use open_shen_ecs::prelude::{WorldKind, WorldOwner};
        use open_shen_feature_exploration::open_world::group_link::GroupLinkReads;

        let (mut world, player) = unborn_world();
        let run = |world: &mut World, line: &str| {
            group_link(world, player, &super::args::tokenize(line).unwrap())
        };

        let refused = Err("100000001 is not in their own world".to_owned());
        assert_eq!(run(&mut world, "clear"), refused);

        world.insert_resource(WorldOwner { uid: Uid(100_000_001), kind: WorldKind::Big });
        world.insert_resource(GroupLinkReads {
            open_schedule: |_, _, _| Some(2016001),
            ..GroupLinkReads::default()
        });

        let ok = |line: &str| Ok(vec![line.to_owned()]);
        assert_eq!(
            run(&mut world, "register 20160112 2016"),
            ok("registered bundle 20160112")
        );
        let again = Err("bundle 20160112 refused".to_owned());
        assert_eq!(run(&mut world, "REGISTER 20160112 2016"), again);
        assert_eq!(
            run(&mut world, "activate 20160112"),
            ok("activated bundle 20160112")
        );
        assert_eq!(
            run(&mut world, "unregister 20160112 force"),
            ok("unregistered bundle 20160112")
        );
        assert_eq!(
            run(&mut world, "clear"),
            ok("cleared every group link bundle")
        );
        for bad in [
            "",
            "finish",
            "register 20160112",
            "unregister 1 now",
            "activate x",
        ] {
            assert_eq!(
                run(&mut world, bad),
                Err(format!("usage: {GROUP_LINK_USAGE}")),
                "{bad}"
            );
        }
    }

    #[test]
    fn prop_and_setprop_are_one_command() {
        let specs = stock();
        let prop = specs.iter().find(|spec| spec.name == "prop").unwrap();
        assert_eq!(prop.aliases, ["setprop"]);
        assert_eq!(prop.node, Some("command.setprop"));
    }
}
