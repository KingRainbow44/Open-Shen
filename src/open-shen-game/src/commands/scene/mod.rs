//! The world commands on scene groups, worktops, level tags, dungeons and rand tasks.

pub mod combat;
#[cfg(feature = "world-play")]
pub(crate) mod play;
pub(crate) mod spawn;

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, Text, arg, command, literal,
    player, text,
};
use open_shen_ecs::prelude::{
    Entity, GameData, PlayerUid, With, World, WorldCommand, WorldExec, WorldOwner,
};
use open_shen_lua::ScriptEvent;
use open_shen_transport::admin::AdminError;
use open_shen_types::{ConfigId, DungeonId, EntityCategory, EntityId, GroupId, Retcode, Uid};
use open_shen_world_dungeon::enter::candidate::form_by_gm;
use open_shen_world_gadget::chest::set_chest_drop_tag;
use open_shen_world_gadget::interact::worktop::{Worktop, select_by_gm};
use open_shen_world_group::GroupError;
use open_shen_world_group::api::{find_group, find_or_load_group, member};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::dynamic::{DynamicGroups, register_dynamic_group};
use open_shen_world_group::group::variable::set_variable;
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_group::load::{UnloadReason, unload_group};
use open_shen_world_group::suite::{
    ChestRecords, RefreshRequest, SuiteRef, add_extra_suite, refresh,
};
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::error::SceneError;
use open_shen_world_scene::ids::{InScene, LevelTagId};
use open_shen_world_scene::scene::tags::change_level_tag;
use tracing::warn;

use super::lookup::GROUP_ARG;
use super::lookup::choices::{event, event_of};

const NOT_IN_A_SCENE: &str = "The player is not in a scene. Try again once their scene has loaded.";

const SUITE_ARG: &str = "suite";
const EVENT_ARG: &str = "event";
const PARAM_ARGS: [&str; 3] = ["param1", "param2", "param3"];
const SOURCE_ARG: &str = "source";
const CONFIG_ARG: &str = "config_id";
const DROP_TAG_ARG: &str = "drop_tag";
const LEVEL_ARG: &str = "level";
const VARIABLE_ARG: &str = "variable";
const VALUE_ARG: &str = "value";
const WORKTOP_ARG: &str = "worktop";
const OPTION_ARG: &str = "option";
const LEVEL_TAG_ARG: &str = "level_tag";
const DUNGEON_ARG: &str = "dungeon";
const RAND_TASK_ARG: &str = "rand_task";

const GM_REVISE_LEVEL: u32 = 0;

pub(crate) fn suite() -> WorldCommand {
    command("suite", "command.suite")
        .summary("Add a suite to a group loaded in a player's scene.")
        .target(TargetRule::Online)
        .then(player().then(group_arg().then(suite_arg().runs(add_suite as WorldExec))))
}

pub(crate) fn dynamicgroup() -> WorldCommand {
    command("dynamicgroup", "command.dynamicgroup")
        .summary("Register a group of a player's scene that loads by distance.")
        .target(TargetRule::Online)
        .then(
            literal("reg")
                .summary("Register the group with the player as its owner.")
                .then(player().then(group_arg().runs(register as WorldExec))),
        )
}

pub(crate) fn group() -> WorldCommand {
    let int = |name| arg(name, ArgType::int(i64::MIN, i64::MAX));
    let [param1, param2, param3] = PARAM_ARGS;
    let raised = group_arg().then(
        arg(EVENT_ARG, event())
            .runs(raise_event as WorldExec)
            .optional(int(param1))
            .optional(int(param2))
            .optional(int(param3))
            .optional(arg(SOURCE_ARG, ArgType::word("<source>"))),
    );
    let tag = arg(DROP_TAG_ARG, ArgType::lookup(LookupKey::DropTag))
        .runs(drop_tag as WorldExec)
        .optional(arg(LEVEL_ARG, ArgType::int(0, u32::MAX.into())));
    let tagged =
        group_arg().then(arg(CONFIG_ARG, ArgType::lookup(LookupKey::GroupConfig)).then(tag));
    let set = group_arg().then(
        arg(VARIABLE_ARG, ArgType::lookup(LookupKey::GroupVar))
            .then(int(VALUE_ARG).runs(set_var as WorldExec)),
    );
    let reloaded = group_arg().runs(reload as WorldExec);
    let refreshed = group_arg().then(suite_arg().runs(refresh_suite as WorldExec));

    command("group", "command.group")
        .summary("Raise a script event on, or change, a group loaded in a player's scene.")
        .target(TargetRule::Online)
        .then(subcommand(
            "event",
            "Raise a script event on the group.",
            raised,
        ))
        .then(subcommand(
            "droptag",
            "Retag a standing common chest of the group.",
            tagged,
        ))
        .then(subcommand(
            "setvar",
            "Set a variable the group's script declares.",
            set,
        ))
        .then(subcommand(
            "reload",
            "Unload the group and load it again from its save.",
            reloaded,
        ))
        .then(subcommand(
            "suite",
            "Refresh the group to a suite, as its script would.",
            refreshed,
        ))
}

pub(crate) fn worktop() -> WorldCommand {
    let option = arg(OPTION_ARG, ArgType::int(0, u32::MAX.into())).runs(select as WorldExec);

    command("worktop", "command.worktop")
        .summary("Select a worktop option as the player's client would, triggers included.")
        .target(TargetRule::Online)
        .then(player().then(arg(WORKTOP_ARG, ArgType::int(1, u32::MAX.into())).then(option)))
}

pub(crate) fn leveltag() -> WorldCommand {
    let tag = arg(LEVEL_TAG_ARG, ArgType::lookup(LookupKey::LevelTag));

    command("leveltag", "command.leveltag")
        .summary("Change to a level tag in a player's own world.")
        .target(TargetRule::Online)
        .then(player().then(tag.runs(change_tag as WorldExec)))
}

pub(crate) fn dungeon() -> WorldCommand {
    command("dungeon", "command.dungeon")
        .summary("Enter a dungeon from where the player stands.")
        .target(TargetRule::Online)
        .then(player().then(dungeon_arg().runs(enter_dungeon as WorldExec)))
}

pub(crate) fn dungeonteam() -> WorldCommand {
    command("dungeonteam", "command.dungeonteam")
        .summary("Form the host's ready co-op team of every world player for a dungeon.")
        .target(TargetRule::Online)
        .then(player().then(dungeon_arg().runs(form_team as WorldExec)))
}

pub(crate) fn randtask() -> WorldCommand {
    let task = arg(RAND_TASK_ARG, ArgType::lookup(LookupKey::RandTask));

    command("randtask", "command.randtask")
        .summary("Spawn a random task at the nearest point of the player's zone.")
        .target(TargetRule::Online)
        .then(player().then(task.runs(spawn_rand_task as WorldExec)))
}

/// `<subcommand> <player> <group> ...`.
fn subcommand(name: &str, summary: &str, group: NodeDef<WorldExec>) -> NodeDef<WorldExec> {
    literal(name).summary(summary).then(player().then(group))
}

fn group_arg() -> NodeDef<WorldExec> {
    arg(GROUP_ARG, ArgType::lookup(LookupKey::Group))
}

fn suite_arg() -> NodeDef<WorldExec> {
    arg(SUITE_ARG, ArgType::lookup(LookupKey::Suite))
}

fn dungeon_arg() -> NodeDef<WorldExec> {
    arg(DUNGEON_ARG, ArgType::lookup(LookupKey::Dungeon))
}

/// Where the player stands.
fn presence(world: &World, player: Entity) -> Result<ScenePresence, Failure> {
    world
        .get::<ScenePresence>(player)
        .copied()
        .ok_or_else(|| Failure::refused(NOT_IN_A_SCENE))
}

/// The group the line names, loaded in the player's scene.
fn loaded_group(
    world: &mut World,
    player: Entity,
    args: &Args,
) -> Result<(GroupId, Entity), Failure> {
    let group_id = GroupId(args.id(GROUP_ARG)?);
    let scene = presence(world, player)?.scene;
    let group = find_group(world, scene, group_id).ok_or_else(|| {
        Failure::not_found(format!(
            "Group {} is not loaded in the player's scene.",
            group_id.0
        ))
    })?;

    Ok((group_id, group))
}

fn group_refusal(error: GroupError) -> Failure {
    match error {
        GroupError::NoSuchSuite { group, suite } => {
            Failure::not_found(format!("Group {group} has no suite {suite}."))
        }
        GroupError::NoSuchVariable { group, name } => {
            Failure::not_found(format!("Group {group} declares no variable {name}."))
        }
        GroupError::NoScript(group, scene) => {
            Failure::not_found(format!("Group {group} has no script in scene {scene}."))
        }
        GroupError::NotLoaded(group) => Failure::not_found(format!("Group {group} is not loaded.")),
        GroupError::NoScriptInputs => Failure::refused("Scripts cannot run in this world."),
        GroupError::LuaRunning => {
            Failure::refused("A script is running right now. Try again in a moment.")
        }
        other => {
            warn!("GM group change refused: {other}");
            Failure::refused("The group refused the change. The server log has the reason.")
        }
    }
}

/// Adds an extra suite to a group loaded in the player's scene.
fn add_suite(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let suite = args.id(SUITE_ARG)?;
    let (group_id, group) = loaded_group(world, player, args)?;

    add_extra_suite(world, group, suite).map_err(group_refusal)?;

    Ok(Reply::success(text!(
        "Added suite {suite:value} to group {group:value}.",
        suite,
        group = group_id.0
    )))
}

/// Registers a `dynamic_load` group of the player's scene, held by the player.
fn register(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let group = GroupId(args.id(GROUP_ARG)?);
    let uid = player_uid(world, player)?;
    let scene = presence(world, player)?.scene_id;

    register_dynamic_group(world, uid, scene, group, GM_REVISE_LEVEL).map_err(group_refusal)?;
    if !world.resource::<DynamicGroups>().holds(scene, group) {
        return Err(Failure::refused(format!(
            "Group {} of scene {} does not load by distance, so it cannot be registered.",
            group.0, scene.0
        )));
    }

    Ok(Reply::success(text!(
        "Registered dynamic group {group:value} in scene {scene:value}.",
        group = group.0,
        scene = scene.0
    )))
}

/// A script event on a group loaded in the player's scene, with its params and `source_name`.
fn raise_event(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let name = args.str(EVENT_ARG)?;
    let kind = event_of(name)
        .ok_or_else(|| Failure::internal(format!("{name} is not a script event.")))?;
    let [param1, param2, param3] = PARAM_ARGS.map(|param| args.i64_or(param, 0));

    let uid = player_uid(world, player)?;
    let (group_id, group) = loaded_group(world, player, args)?;
    let evt = ScriptEvent {
        param1: param1?,
        param2: param2?,
        param3: param3?,
        uid: Some(uid),
        source_name: args.str_or(SOURCE_ARG, "")?.to_owned(),
        ..Default::default()
    };

    raise(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));

    Ok(Reply::success(text!(
        "Raised {event:value} on group {group:value}.",
        event = kind.lua_name(),
        group = group_id.0
    )))
}

/// Sets a loaded common chest's drop tag, for a tag with no `Server/ChestDrop` row.
fn drop_tag(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let config = ConfigId(args.id(CONFIG_ARG)?);
    let tag = args.str(DROP_TAG_ARG)?.to_owned();
    let level = match args.has(LEVEL_ARG) {
        true => Some(args.u32(LEVEL_ARG)?),
        false => None,
    };

    let (group_id, group) = loaded_group(world, player, args)?;
    let gadget = member(world, group, MemberKind::Gadget, config).ok_or_else(|| {
        Failure::not_found(format!(
            "Group {} has no gadget {} standing.",
            group_id.0, config.0
        ))
    })?;

    let reply = text!(
        "Chest {config:value} of group {group:value} now drops {tag:value}.",
        config = config.0,
        group = group_id.0,
        tag
    );
    if !set_chest_drop_tag(world, gadget, tag, level) {
        return Err(Failure::invalid(format!(
            "Gadget {} of group {} is not a common chest.",
            config.0, group_id.0
        )));
    }

    Ok(Reply::success(reply))
}

/// Sets a variable the group's script declares, raising its `VARIABLE_CHANGE`.
fn set_var(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let name = args.str(VARIABLE_ARG)?;
    let value = args.i64(VALUE_ARG)?;
    let (group_id, group) = loaded_group(world, player, args)?;

    set_variable(world, group, name, value).map_err(group_refusal)?;

    Ok(Reply::success(text!(
        "Set {name:value} of group {group:value} to {value:value}.",
        name,
        group = group_id.0,
        value
    )))
}

/// Reloads the group from its save.
fn reload(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let group_id = GroupId(args.id(GROUP_ARG)?);
    let scene = presence(world, player)?.scene;
    if let Some(group) = find_group(world, scene, group_id) {
        unload_group(world, group, UnloadReason::Gm);
    }

    find_or_load_group(world, scene, group_id).ok_or_else(|| {
        Failure::refused(format!(
            "Group {} does not load in the player's scene now.",
            group_id.0
        ))
    })?;

    Ok(Reply::success(text!(
        "Reloaded group {group:value}.",
        group = group_id.0
    )))
}

/// Sends the group to a suite by the path script `RefreshGroup` takes.
fn refresh_suite(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let suite = args.id(SUITE_ARG)?;
    let (group_id, group) = loaded_group(world, player, args)?;
    let request = RefreshRequest {
        suite: SuiteRef::Index(suite),
        exclude_current: false,
        chest_records: ChestRecords::Clear,
    };

    let now = refresh(world, group, request).map_err(group_refusal)?;
    if now != suite {
        return Ok(Reply::warning(text!(
            "Group {group:value} stays on suite {now:value}, since it bans refreshes. Its next \
             refresh goes to suite {suite:value}.",
            group = group_id.0,
            now,
            suite
        )));
    }

    Ok(Reply::success(text!(
        "Refreshed group {group:value} to suite {suite:value}.",
        group = group_id.0,
        suite
    )))
}

/// `worktop`'s first argument: a gadget entity id by its category bits, else a config id.
#[derive(Debug, PartialEq, Eq)]
enum WorktopRef {
    Entity(EntityId),
    Config(ConfigId),
}

impl WorktopRef {
    fn of(raw: u32) -> Self {
        let entity = EntityId::from_raw(raw);
        match entity.category() {
            Some(EntityCategory::Gadget) => Self::Entity(entity),
            _ => Self::Config(ConfigId(raw)),
        }
    }
}

/// Selects a worktop option along `SelectWorktopOptionReq`'s path, reach check included.
fn select(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let option = args.u32(OPTION_ARG)?;
    let scene = presence(world, player)?.scene;
    let id = match WorktopRef::of(args.u32(WORKTOP_ARG)?) {
        WorktopRef::Entity(id) => id,
        WorktopRef::Config(config) => worktop_by_config(world, scene, config)?,
    };

    let worktop = id.raw();
    let selected = select_by_gm(world, player, id, option).map_err(|retcode| {
        Failure::refused(format!(
            "Worktop {worktop} refused option {option}. {}",
            AdminError::Rejected(Retcode(retcode.0))
        ))
    })?;
    if selected.group_id.0 == 0 {
        return Ok(Reply::success(text!(
            "Selected option {option:value} on worktop {worktop:value}, which is not in a group, \
             so no event was raised.",
            option,
            worktop
        )));
    }

    Ok(Reply::success(text!(
        "Selected option {option:value} on worktop {worktop:value} (config {config:value} of \
         group {group:value}) and raised {event:value}.",
        option,
        worktop,
        config = selected.config_id.0,
        group = selected.group_id.0,
        event = EventType::SelectOption.lua_name()
    )))
}

/// The one worktop of `scene` with that config id.
///
/// Several are listed for the caller to pick.
fn worktop_by_config(
    world: &mut World,
    scene: Entity,
    config: ConfigId,
) -> Result<EntityId, Failure> {
    let mut worktops = world.query_filtered::<(&InScene, &FromGroup), With<Worktop>>();
    let mut found: Vec<EntityId> = worktops
        .iter(world)
        .filter(|(in_scene, from)| in_scene.scene == scene && from.config_id == config)
        .map(|(in_scene, _)| in_scene.id)
        .collect();
    found.sort_unstable();

    match found.as_slice() {
        [] => Err(Failure::not_found(format!(
            "No worktop {} is in the player's scene.",
            config.0
        ))),
        [id] => Ok(*id),
        several => {
            let ids: Vec<String> = several.iter().map(|id| id.raw().to_string()).collect();
            Err(Failure::invalid(format!(
                "Worktop {} matches the entities {}. Give one of them by its entity id.",
                config.0,
                ids.join(", ")
            )))
        }
    }
}

/// Changes the level tag, which is the world owner's, without the cooldown check.
fn change_tag(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let tag = args.id(LEVEL_TAG_ARG)?;
    let uid = player_uid(world, player)?;
    if world
        .get_resource::<WorldOwner>()
        .is_none_or(|owner| owner.uid != uid)
    {
        return Err(Failure::refused(format!(
            "Player {uid} is not in their own world. Only the world owner's level tags change."
        )));
    }

    let data = world.resource::<GameData>().0.clone();
    let scene_id = data
        .scene()
        .level_tags
        .get(tag)
        .ok_or_else(|| Failure::not_found(format!("No level tag has the id {tag}.")))?
        .scene_id;
    change_level_tag(world, scene_id, LevelTagId(tag)).map_err(|error| match error {
        SceneError::LevelTagActive(_) => {
            Failure::refused(format!("Level tag {tag} is already active."))
        }
        other => {
            warn!("GM level tag {tag} refused: {other}");
            Failure::refused("The level tag did not change. The server log has the reason.")
        }
    })?;

    Ok(Reply::success(text!(
        "Changed the level tag to {tag:value}.",
        tag
    )))
}

/// Enters the dungeon without an entrance point.
fn enter_dungeon(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id(DUNGEON_ARG)?;
    crate::seam::enter_by_gm(world, player, DungeonId(id)).map_err(|retcode| {
        Failure::refused(format!(
            "Dungeon {id} cannot be entered. {}",
            AdminError::Rejected(retcode)
        ))
    })?;

    Ok(Reply::success(text!("Entering dungeon {id:value}.", id)))
}

/// Forms the host's lobby for a dungeon the 7.2 client offers none for.
fn form_team(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id(DUNGEON_ARG)?;
    let members = form_by_gm(world, player, DungeonId(id)).map_err(|retcode| {
        Failure::refused(format!(
            "No team could be formed for dungeon {id}. {}",
            AdminError::Rejected(Retcode(retcode.0))
        ))
    })?;

    let formed = Text::new()
        .plain("Formed a ready team of ")
        .counted(members.try_into().unwrap_or(i64::MAX), "player", "players")
        .append(text!(" for dungeon {id:value}.", id));

    Ok(Reply::success(formed))
}

/// Spawns this rand task nearby, after clearing the scene's tasks.
fn spawn_rand_task(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let id = args.id(RAND_TASK_ARG)?;
    crate::seam::create_rand_task_by_gm(world, player, id).map_err(Failure::refused)?;

    Ok(Reply::success(text!("Spawned random task {id:value}.", id)))
}

fn player_uid(world: &World, player: Entity) -> Result<Uid, Failure> {
    world
        .get::<PlayerUid>(player)
        .map(|uid| uid.0)
        .ok_or_else(|| Failure::internal("The target is not a player."))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::CommandDef;

    use super::*;
    use crate::commands::line::handler::Handler;
    use crate::commands::testing::{assert_canonical_round_trips, assert_split_as_listed, parsed};

    fn suite() -> CommandDef<Handler> {
        super::suite().map_runs(Handler::World)
    }

    fn dynamicgroup() -> CommandDef<Handler> {
        super::dynamicgroup().map_runs(Handler::World)
    }

    fn group() -> CommandDef<Handler> {
        super::group().map_runs(Handler::World)
    }

    fn worktop() -> CommandDef<Handler> {
        super::worktop().map_runs(Handler::World)
    }

    fn leveltag() -> CommandDef<Handler> {
        super::leveltag().map_runs(Handler::World)
    }

    fn dungeon() -> CommandDef<Handler> {
        super::dungeon().map_runs(Handler::World)
    }

    fn dungeonteam() -> CommandDef<Handler> {
        super::dungeonteam().map_runs(Handler::World)
    }

    fn randtask() -> CommandDef<Handler> {
        super::randtask().map_runs(Handler::World)
    }

    fn scene_commands() -> Vec<CommandDef<Handler>> {
        vec![
            suite(),
            dynamicgroup(),
            group(),
            worktop(),
            leveltag(),
            dungeon(),
            dungeonteam(),
            randtask(),
        ]
    }

    /// The args `line` parses to through the scene command it names.
    fn args_of(line: &str) -> Result<Args, String> {
        let command = match line.split(' ').next() {
            Some("suite") => suite(),
            Some("dynamicgroup") => dynamicgroup(),
            Some("group") => group(),
            Some("worktop") => worktop(),
            Some("leveltag") => leveltag(),
            Some("dungeon") => dungeon(),
            Some("dungeonteam") => dungeonteam(),
            Some("randtask") => randtask(),
            other => panic!("{other:?} is no scene command"),
        };

        parsed(command, line)
    }

    fn assert_refused(lines: &[&str]) {
        for line in lines {
            let refused = args_of(line).unwrap_err();

            assert!(refused.starts_with("Error: "), "{line}: {refused}");
        }
    }

    fn id(args: &Args, name: &str) -> u32 {
        args.id(name).unwrap()
    }

    #[test]
    fn the_scene_commands_split_as_the_grant_migration_lists() {
        assert_split_as_listed(scene_commands());
    }

    #[test]
    fn each_scene_commands_canonical_line_parses_back_to_the_same_args() {
        let lines = [
            "suite @s 133004441 1",
            "dynamicgroup REG Lumine 133004441",
            "group event @s 133217160 EVENT_QUEST_START",
            "group event @s 133217160 quest_start 7221003 0 -1 7221003",
            r#"group droptag @s 133007023 344 "no such tag" 0"#,
            "group setvar @s 220128004 big_west -4",
            "group reload @100000002 133301038",
            "group SUITE @s 133004441 3",
            "worktop @s 441004 177",
            "leveltag @s 2",
            "dungeon @s 4382",
            "dungeonteam @s 4048",
            "randtask @s 1",
        ];

        assert_canonical_round_trips(scene_commands(), &lines);
    }

    #[test]
    fn suite_takes_the_target_a_group_and_a_suite() {
        let args = args_of("suite @s 133004441 1").unwrap();

        assert_eq!(
            (id(&args, GROUP_ARG), id(&args, SUITE_ARG)),
            (133_004_441, 1)
        );
        assert_refused(&[
            "suite 133004441 1",
            "suite @s 133004441",
            "suite @s x 1",
            "suite @s 133004441 1 2",
        ]);
    }

    #[test]
    fn dynamicgroup_takes_reg_then_the_target_and_a_group() {
        let args = args_of("dynamicgroup REG @s 133004441").unwrap();

        assert_eq!(id(&args, GROUP_ARG), 133_004_441);
        assert_refused(&[
            "dynamicgroup reg 133004441",
            "dynamicgroup @s reg 133004441",
            "dynamicgroup unreg @s 133004441",
            "dynamicgroup reg @s 1 2",
        ]);
    }

    #[test]
    fn group_event_takes_the_event_by_name_then_optional_params_and_a_source() {
        let bare = args_of("group event @s 133217160 EVENT_QUEST_START").unwrap();
        let full = args_of("group EVENT @s 133217160 quest_start 7221003 0 -1 7221003").unwrap();

        let event = |args: &Args| event_of(args.str(EVENT_ARG).unwrap());
        assert_eq!(event(&bare), Some(EventType::QuestStart));
        assert_eq!(event(&full), Some(EventType::QuestStart));
        assert!(!bare.has(PARAM_ARGS[0]));
        let params = PARAM_ARGS.map(|param| full.i64(param).unwrap());
        assert_eq!(params, [7_221_003, 0, -1]);
        assert_eq!(full.str(SOURCE_ARG), Ok("7221003"));
        assert_refused(&[
            "group event @s 133217160 EVENT_NOPE",
            "group event @s 133217160 EVENT_QUEST_START x",
            "group event @s 133217160 EVENT_QUEST_START 1 2 3 source extra",
            "group event 133217160 EVENT_QUEST_START",
        ]);
    }

    #[test]
    fn group_droptag_takes_a_chest_config_a_tag_and_an_optional_level() {
        let leveled = args_of("group droptag @s 133007023 344 解谜低级蒙德 0").unwrap();
        let quoted = args_of(r#"group DROPTAG @s 133007023 344 "no such tag""#).unwrap();

        assert_eq!(id(&leveled, CONFIG_ARG), 344);
        assert_eq!(leveled.str(DROP_TAG_ARG), Ok("解谜低级蒙德"));
        assert_eq!(leveled.u32(LEVEL_ARG), Ok(0));
        assert_eq!(quoted.str(DROP_TAG_ARG), Ok("no such tag"));
        assert!(!quoted.has(LEVEL_ARG));
        assert_refused(&[
            "group droptag @s 133007023 344",
            "group droptag @s 133007023 x tag",
            "group droptag @s 133007023 344 tag x",
            "group droptag @s 133007023 344 tag 1 2",
        ]);
    }

    #[test]
    fn group_setvar_takes_a_variable_and_a_value() {
        let args = args_of("group setvar @s 220128004 big_west -1").unwrap();

        assert_eq!(args.str(VARIABLE_ARG), Ok("big_west"));
        assert_eq!(args.i64(VALUE_ARG), Ok(-1));
        assert_refused(&[
            "group setvar @s 220128004 big_west",
            "group setvar @s 220128004 big_west x",
            "group setvar @s 220128004 big_west 4 5",
        ]);
    }

    #[test]
    fn group_reload_and_suite_take_the_target_and_a_group() {
        let reloaded = args_of("group RELOAD @s 133301038").unwrap();
        let refreshed = args_of("group suite @s 133004441 3").unwrap();

        assert_eq!(id(&reloaded, GROUP_ARG), 133_301_038);
        assert_eq!(id(&refreshed, SUITE_ARG), 3);
        assert_refused(&[
            "group reload @s 133301038 6",
            "group suite @s 133004441",
            "group suite @s 133004441 -1",
            "group @s suite 133004441 1",
        ]);
    }

    #[test]
    fn worktop_reads_a_gadget_entity_id_by_its_category_else_a_config_id() {
        let gadget = EntityId::new(EntityCategory::Gadget, 42).unwrap();
        let monster = EntityId::new(EntityCategory::Monster, 42).unwrap();

        assert_eq!(
            WorktopRef::of(441_004),
            WorktopRef::Config(ConfigId(441_004))
        );
        assert_eq!(WorktopRef::of(gadget.raw()), WorktopRef::Entity(gadget));
        assert_eq!(
            WorktopRef::of(monster.raw()),
            WorktopRef::Config(ConfigId(monster.raw()))
        );
    }

    #[test]
    fn worktop_takes_the_target_a_worktop_and_an_option() {
        let args = args_of("worktop @s 441004 177").unwrap();

        assert_eq!(args.u32(WORKTOP_ARG), Ok(441_004));
        assert_eq!(args.u32(OPTION_ARG), Ok(177));
        assert_refused(&[
            "worktop 441004 177",
            "worktop @s 441004",
            "worktop @s x 177",
            "worktop @s 441004 -1",
            "worktop @s 441004 177 1",
        ]);
    }

    #[test]
    fn leveltag_dungeon_dungeonteam_and_randtask_take_the_target_and_one_id() {
        let cases = [
            ("leveltag @s 2", LEVEL_TAG_ARG, 2),
            ("dungeon @s 10953", DUNGEON_ARG, 10_953),
            ("dungeonteam @s 4048", DUNGEON_ARG, 4048),
            ("randtask @s 1", RAND_TASK_ARG, 1),
        ];
        for (line, name, expected) in cases {
            assert_eq!(id(&args_of(line).unwrap(), name), expected, "{line}");
        }

        assert_refused(&[
            "leveltag 2",
            "dungeon @s 10953 1",
            "dungeon @s abyss",
            "dungeonteam @s -2",
            "randtask @s",
        ]);
    }

    #[test]
    fn a_group_refusal_names_no_server_internals() {
        let refused = |error| group_refusal(error).text.to_plain();

        assert_eq!(
            refused(GroupError::NoScriptInputs),
            "Scripts cannot run in this world."
        );
        assert_eq!(
            refused(GroupError::AxisPoints(GroupId(1))),
            "The group refused the change. The server log has the reason."
        );
    }
}
