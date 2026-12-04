//! The custom scene, group and worktop commands: `suite`, `dynamicgroup`, `group`, `worktop`,
//! `leveltag`, `dungeon`, `dungeonteam`.

use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, With, World, WorldOwner};
use open_shen_lua::ScriptEvent;
use open_shen_types::{ConfigId, DungeonId, EntityCategory, EntityId, GroupId};
use open_shen_world_dungeon::candidate::form_by_gm;
use open_shen_world_gadget::chest::set_chest_drop_tag;
use open_shen_world_gadget::worktop::{Worktop, select_by_gm};
use open_shen_world_group::api::{find_group, find_or_load_group, member};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::dynamic::{DynamicGroups, register_dynamic_group};
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::group::{FromGroup, MemberKind};
use open_shen_world_group::load::{UnloadReason, unload_group};
use open_shen_world_group::suite::{
    ChestRecords, RefreshRequest, SuiteRef, add_extra_suite, refresh,
};
use open_shen_world_group::variable::set_variable;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, LevelTagId};
use open_shen_world_scene::tags::change_level_tag;

pub(super) const SUITE_USAGE: &str = "suite <group_id> <suite_id>";
pub(super) const DYNAMIC_GROUP_USAGE: &str = "dynamicgroup reg <group_id>";
pub(super) const GROUP_USAGE: &str = "group event <group_id> <EVENT_NAME> [param1] [param2] \
                                      [param3] [source] | group droptag <group_id> <config_id> \
                                      <drop_tag> [level] | group setvar <group_id> <name> <value> | \
                                      group reload <group_id> | group suite <group_id> \
                                      <suite_id>";
pub(super) const WORKTOP_USAGE: &str = "worktop <config_id|entity_id> <option_id>";
pub(super) const LEVEL_TAG_USAGE: &str = "leveltag <level_tag_id>";
pub(super) const DUNGEON_USAGE: &str = "dungeon <dungeon_id>";
pub(super) const DUNGEON_TEAM_USAGE: &str = "dungeonteam <dungeon_id>";
pub(super) const RAND_TASK_USAGE: &str = "randtask <rand_task_id>";

const GM_REVISE_LEVEL: u32 = 0;

/// Official GM `GROUP_SUITE ADD_EXTRA`: only a group loaded in the player's scene.
pub(super) fn suite(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (group_id, suite) = suite_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let group = find_group(world, scene, group_id)
        .ok_or_else(|| format!("group {} is not loaded in the player's scene", group_id.0))?;

    add_extra_suite(world, group, suite).map_err(|error| error.to_string())?;

    Ok(vec![format!("added suite {suite} to group {}", group_id.0)])
}

/// Official GM `DYNAMICGROUP REG`: a `dynamic_load` group of the player's scene, held by them.
pub(super) fn dynamic_group(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let group = dynamic_group_args(args)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene_id;

    register_dynamic_group(world, uid, scene, group, GM_REVISE_LEVEL)
        .map_err(|error| error.to_string())?;
    if !world.resource::<DynamicGroups>().holds(scene, group) {
        return Err(format!(
            "group {} is not a dynamic_load group of scene {}",
            group.0, scene.0
        ));
    }

    Ok(vec![format!(
        "registered dynamic group {} in scene {}",
        group.0, scene.0
    )])
}

/// What `group event` raises: the event, its first three params and its `source_name`.
#[derive(Debug, PartialEq, Eq)]
struct GroupEventArgs {
    group: GroupId,
    kind: EventType,
    params: [i64; 3],
    source: String,
}

/// What `group droptag` gives a chest: the tag, and the level its row is picked at if given.
#[derive(Debug, PartialEq, Eq)]
struct DropTagArgs {
    group: GroupId,
    config: ConfigId,
    tag: String,
    level: Option<u32>,
}

/// What `group setvar` writes: a variable the group's script declares.
#[derive(Debug, PartialEq, Eq)]
struct SetVarArgs {
    group: GroupId,
    name: String,
    value: i64,
}

/// `worktop`'s first argument: a gadget entity id by its category bits, else a config id.
#[derive(Debug, PartialEq, Eq)]
enum WorktopRef {
    Entity(EntityId),
    Config(ConfigId),
}

/// A Lua event on a group loaded in the player's scene, or `droptag` on one of its chests.
pub(super) fn group(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let action = args.first().map(|action| action.to_ascii_lowercase());
    match action.as_deref() {
        Some("droptag") => return drop_tag(world, player, args),
        Some("setvar") => return set_var(world, player, args),
        Some("reload") => return reload(world, player, args),
        Some("suite") => return refresh_suite(world, player, args),
        _ => {}
    }

    let GroupEventArgs {
        group: group_id,
        kind,
        params: [param1, param2, param3],
        source,
    } = group_event_args(args)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let group = find_group(world, scene, group_id)
        .ok_or_else(|| format!("group {} is not loaded in the player's scene", group_id.0))?;

    let evt = ScriptEvent {
        param1,
        param2,
        param3,
        uid: Some(uid),
        source_name: source,
        ..Default::default()
    };
    let event = GroupEvent::new(kind, GroupTarget::Group(group), evt);
    raise(world, event);

    Ok(vec![format!(
        "raised {} on group {}",
        kind.lua_name(),
        group_id.0
    )])
}

/// No official twin: a loaded common chest's tag, for a tag with no `Server/ChestDrop` row.
fn drop_tag(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let DropTagArgs {
        group: group_id,
        config,
        tag,
        level,
    } = drop_tag_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let group = find_group(world, scene, group_id)
        .ok_or_else(|| format!("group {} is not loaded in the player's scene", group_id.0))?;
    let gadget = member(world, group, MemberKind::Gadget, config)
        .ok_or_else(|| format!("group {} has no gadget {} standing", group_id.0, config.0))?;

    let reply = format!("chest {} of group {} now drops {tag}", config.0, group_id.0);
    if !set_chest_drop_tag(world, gadget, tag, level) {
        return Err(format!(
            "gadget {} of group {} is not a common chest",
            config.0, group_id.0
        ));
    }

    Ok(vec![reply])
}

/// Official GM `GROUP SETVAR`: a declared variable, raising its `VARIABLE_CHANGE`.
fn set_var(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let SetVarArgs {
        group: group_id,
        name,
        value,
    } = set_var_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let group = find_group(world, scene, group_id)
        .ok_or_else(|| format!("group {} is not loaded in the player's scene", group_id.0))?;

    set_variable(world, group, &name, value).map_err(|error| error.to_string())?;

    Ok(vec![format!(
        "set {name} of group {} to {value}",
        group_id.0
    )])
}

/// Official GM `GROUP UNLOAD` then `GROUP LOAD`: the group saved, then loaded from its save.
fn reload(world: &mut World, player: Entity, args: &[String]) -> Result<Vec<String>, String> {
    let group_id = reload_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    if let Some(group) = find_group(world, scene, group_id) {
        unload_group(world, group, UnloadReason::Gm);
    }

    find_or_load_group(world, scene, group_id).ok_or_else(|| {
        format!(
            "group {} does not load in the player's scene now",
            group_id.0
        )
    })?;

    Ok(vec![format!("reloaded group {}", group_id.0)])
}

/// Official GM `GROUP REFRESH <group_id> <suite>`: script `RefreshGroup`'s path to that suite.
fn refresh_suite(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (group_id, suite) = group_suite_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let group = find_group(world, scene, group_id)
        .ok_or_else(|| format!("group {} is not loaded in the player's scene", group_id.0))?;

    let request = RefreshRequest {
        suite: SuiteRef::Index(suite),
        exclude_current: false,
        chest_records: ChestRecords::Clear,
    };
    let now = refresh(world, group, request).map_err(|error| error.to_string())?;
    if now != suite {
        return Ok(vec![format!(
            "group {} stays on suite {now} (ban_refresh); its next refresh goes to suite {suite}",
            group_id.0
        )]);
    }

    Ok(vec![format!(
        "refreshed group {} to suite {suite}",
        group_id.0
    )])
}

/// `SelectWorktopOptionReq`'s path with every check; official GM `WORKTOP_SELECT` skips reach.
pub(super) fn worktop(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let (target, option) = worktop_args(args)?;
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or("the player is in no scene")?
        .scene;
    let id = match target {
        WorktopRef::Entity(id) => id,
        WorktopRef::Config(config) => worktop_by_config(world, scene, config)?,
    };

    let selected = select_by_gm(world, player, id, option)
        .map_err(|retcode| format!("worktop {} refused option {option}: {retcode:?}", id.raw()))?;
    let worktop = id.raw();
    if selected.group_id.0 == 0 {
        return Ok(vec![format!(
            "selected option {option} on worktop {worktop}, which is in no group: no event raised"
        )]);
    }

    Ok(vec![format!(
        "selected option {option} on worktop {worktop} (config {} of group {}): raised {}",
        selected.config_id.0,
        selected.group_id.0,
        EventType::SelectOption.lua_name()
    )])
}

/// The one worktop of `scene` with that config id; several are listed for the caller to pick.
fn worktop_by_config(
    world: &mut World,
    scene: Entity,
    config: ConfigId,
) -> Result<EntityId, String> {
    let mut worktops = world.query_filtered::<(&InScene, &FromGroup), With<Worktop>>();
    let mut found: Vec<EntityId> = worktops
        .iter(world)
        .filter(|(in_scene, from)| in_scene.scene == scene && from.config_id == config)
        .map(|(in_scene, _)| in_scene.id)
        .collect();
    found.sort_unstable();

    match found.as_slice() {
        [] => Err(format!("no worktop {} in the player's scene", config.0)),
        [id] => Ok(*id),
        several => {
            let ids: Vec<String> = several.iter().map(|id| id.raw().to_string()).collect();
            Err(format!(
                "worktop {} matches entities {}; give one of them",
                config.0,
                ids.join(", ")
            ))
        }
    }
}

/// Official GM `LEVEL_TAG CHANGE` without its cooldown check; the tags are the owner's.
pub(super) fn level_tag(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let tag = one_id(args, LEVEL_TAG_USAGE)?;
    let uid = world.get::<PlayerUid>(player).ok_or("no player here")?.0;
    if world
        .get_resource::<WorldOwner>()
        .is_none_or(|owner| owner.uid != uid)
    {
        return Err(format!("{uid} is not in their own world"));
    }

    let data = world.resource::<GameData>().0.clone();
    let scene_id = data
        .scene()
        .level_tags
        .get(tag)
        .ok_or_else(|| format!("no level tag {tag}"))?
        .scene_id;
    change_level_tag(world, scene_id, LevelTagId(tag)).map_err(|error| error.to_string())?;

    Ok(vec![format!("changed level tag to {tag}")])
}

/// Official GM `DUNGEON <id>`: the dungeon entry with no entrance point.
pub(super) fn dungeon(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let id = one_id(args, DUNGEON_USAGE)?;
    crate::seam::enter_by_gm(world, player, DungeonId(id))
        .map_err(|retcode| format!("cannot enter dungeon {id}: {retcode:?}"))?;
    Ok(vec![format!("entering dungeon {id}")])
}

/// No official twin: the host's lobby for a dungeon the 7.2 client offers none for.
pub(super) fn dungeon_team(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let id = one_id(args, DUNGEON_TEAM_USAGE)?;
    let members = form_by_gm(world, player, DungeonId(id))
        .map_err(|retcode| format!("cannot form a team for dungeon {id}: {retcode:?}"))?;
    Ok(vec![format!(
        "formed a ready team of {members} for dungeon {id}"
    )])
}

/// Official GM `RANDTASK TRYCREATE`: the scene's tasks cleared, then this one nearby.
pub(super) fn rand_task(
    world: &mut World,
    player: Entity,
    args: &[String],
) -> Result<Vec<String>, String> {
    let id = one_id(args, RAND_TASK_USAGE)?;
    crate::seam::create_rand_task_by_gm(world, player, id)?;
    Ok(vec![format!("spawned rand task {id}")])
}

fn suite_args(args: &[String]) -> Result<(GroupId, u32), String> {
    let usage = || format!("usage: {SUITE_USAGE}");
    let [group, suite] = args else {
        return Err(usage());
    };

    let group = group.parse().map(GroupId).map_err(|_| usage())?;
    let suite = suite.parse().map_err(|_| usage())?;

    Ok((group, suite))
}

fn dynamic_group_args(args: &[String]) -> Result<GroupId, String> {
    let usage = || format!("usage: {DYNAMIC_GROUP_USAGE}");
    let [action, group] = args else {
        return Err(usage());
    };
    if !action.eq_ignore_ascii_case("reg") {
        return Err(usage());
    }

    group.parse().map(GroupId).map_err(|_| usage())
}

fn group_event_args(args: &[String]) -> Result<GroupEventArgs, String> {
    let usage = || format!("usage: {GROUP_USAGE}");
    let [action, group, event, rest @ ..] = args else {
        return Err(usage());
    };
    if !action.eq_ignore_ascii_case("event") || rest.len() > 4 {
        return Err(usage());
    }

    let group = group.parse().map(GroupId).map_err(|_| usage())?;
    let kind = EventType::ALL
        .iter()
        .find(|kind| kind.lua_name().eq_ignore_ascii_case(event))
        .copied()
        .ok_or_else(|| format!("no event {event}"))?;
    let mut params = [0; 3];
    for (param, text) in params.iter_mut().zip(rest) {
        *param = text.parse().map_err(|_| usage())?;
    }
    let source = rest.get(3).cloned().unwrap_or_default();

    Ok(GroupEventArgs {
        group,
        kind,
        params,
        source,
    })
}

fn drop_tag_args(args: &[String]) -> Result<DropTagArgs, String> {
    let usage = || format!("usage: {GROUP_USAGE}");
    let [_, group, config, tag, level @ ..] = args else {
        return Err(usage());
    };
    if level.len() > 1 {
        return Err(usage());
    }

    let group = group.parse().map(GroupId).map_err(|_| usage())?;
    let config = config.parse().map(ConfigId).map_err(|_| usage())?;
    let level = match level.first() {
        Some(level) => Some(level.parse().map_err(|_| usage())?),
        None => None,
    };

    Ok(DropTagArgs {
        group,
        config,
        tag: tag.clone(),
        level,
    })
}

fn set_var_args(args: &[String]) -> Result<SetVarArgs, String> {
    let usage = || format!("usage: {GROUP_USAGE}");
    let [_, group, name, value] = args else {
        return Err(usage());
    };

    Ok(SetVarArgs {
        group: group.parse().map(GroupId).map_err(|_| usage())?,
        name: name.clone(),
        value: value.parse().map_err(|_| usage())?,
    })
}

fn reload_args(args: &[String]) -> Result<GroupId, String> {
    let usage = || format!("usage: {GROUP_USAGE}");
    let [_, group] = args else {
        return Err(usage());
    };

    group.parse().map(GroupId).map_err(|_| usage())
}

fn group_suite_args(args: &[String]) -> Result<(GroupId, u32), String> {
    let usage = || format!("usage: {GROUP_USAGE}");
    let [_, group, suite] = args else {
        return Err(usage());
    };

    let group = group.parse().map(GroupId).map_err(|_| usage())?;
    let suite = suite.parse().map_err(|_| usage())?;

    Ok((group, suite))
}

fn worktop_args(args: &[String]) -> Result<(WorktopRef, u32), String> {
    let usage = || format!("usage: {WORKTOP_USAGE}");
    let [target, option] = args else {
        return Err(usage());
    };

    let target: u32 = target.parse().map_err(|_| usage())?;
    let option = option.parse().map_err(|_| usage())?;
    let entity = EntityId::from_raw(target);
    let target = if entity.category() == Some(EntityCategory::Gadget) {
        WorktopRef::Entity(entity)
    } else {
        WorktopRef::Config(ConfigId(target))
    };

    Ok((target, option))
}

fn one_id(args: &[String], usage: &str) -> Result<u32, String> {
    let [id] = args else {
        return Err(format!("usage: {usage}"));
    };
    id.parse().map_err(|_| format!("usage: {usage}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::args::tokenize;

    #[test]
    fn suite_takes_a_group_and_a_suite_id() {
        let parse = |line: &str| suite_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {SUITE_USAGE}"));

        assert_eq!(parse("133004441 1"), Ok((GroupId(133_004_441), 1)));
        for refused in ["", "133004441", "133004441 1 2", "x 1", "133004441 -1"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn dynamicgroup_takes_reg_and_a_group_id() {
        let parse = |line: &str| dynamic_group_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {DYNAMIC_GROUP_USAGE}"));

        assert_eq!(parse("reg 133004441"), Ok(GroupId(133_004_441)));
        assert_eq!(parse("REG 133004441"), Ok(GroupId(133_004_441)));
        for refused in [
            "",
            "reg",
            "133004441",
            "unreg 133004441",
            "reg x",
            "reg 1 2",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn group_event_takes_a_group_an_event_name_and_optional_params_and_source() {
        let parse = |line: &str| group_event_args(&tokenize(line).unwrap());
        let event = |params: [i64; 3], source: &str| GroupEventArgs {
            group: GroupId(133_217_160),
            kind: EventType::QuestStart,
            params,
            source: source.to_owned(),
        };

        assert_eq!(
            parse("event 133217160 EVENT_QUEST_START"),
            Ok(event([0; 3], ""))
        );
        assert_eq!(
            parse("event 133217160 event_quest_start 7221003 0 -1 7221003"),
            Ok(event([7_221_003, 0, -1], "7221003"))
        );
        assert_eq!(
            parse("event 133217160 EVENT_QUEST_START 7221003"),
            Ok(event([7_221_003, 0, 0], ""))
        );
    }

    #[test]
    fn group_event_refuses_an_unknown_event_or_a_bad_param() {
        let parse = |line: &str| group_event_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {GROUP_USAGE}"));

        assert_eq!(
            parse("event 133217160 EVENT_NOPE"),
            Err("no event EVENT_NOPE".to_owned())
        );
        for refused in [
            "",
            "event",
            "event 133217160",
            "suite 133217160 EVENT_QUEST_START",
            "event x EVENT_QUEST_START",
            "event 133217160 EVENT_QUEST_START x",
            "event 133217160 EVENT_QUEST_START 1 2 3 source extra",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn group_droptag_takes_a_group_a_chest_a_tag_and_an_optional_level() {
        let parse = |line: &str| drop_tag_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {GROUP_USAGE}"));
        let tagged = |tag: &str, level| DropTagArgs {
            group: GroupId(133_007_023),
            config: ConfigId(344),
            tag: tag.to_owned(),
            level,
        };

        assert_eq!(
            parse("droptag 133007023 344 解谜低级蒙德 0"),
            Ok(tagged("解谜低级蒙德", Some(0)))
        );
        assert_eq!(
            parse("DROPTAG 133007023 344 \"no such tag\""),
            Ok(tagged("no such tag", None))
        );
        for refused in [
            "droptag",
            "droptag 133007023 344",
            "droptag x 344 tag",
            "droptag 133007023 x tag",
            "droptag 133007023 344 tag x",
            "droptag 133007023 344 tag 1 2",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn group_setvar_takes_a_group_a_variable_name_and_a_value() {
        let parse = |line: &str| set_var_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {GROUP_USAGE}"));

        assert_eq!(
            parse("setvar 220128004 big_west 4"),
            Ok(SetVarArgs {
                group: GroupId(220_128_004),
                name: "big_west".to_owned(),
                value: 4,
            })
        );
        assert_eq!(
            parse("SETVAR 220128004 Big_West -1").map(|set| (set.name, set.value)),
            Ok(("Big_West".to_owned(), -1))
        );
        for refused in [
            "setvar",
            "setvar 220128004 big_west",
            "setvar x big_west 4",
            "setvar 220128004 big_west x",
            "setvar 220128004 big_west 4 5",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn group_reload_takes_one_group() {
        let parse = |line: &str| reload_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {GROUP_USAGE}"));

        assert_eq!(parse("reload 133301038"), Ok(GroupId(133_301_038)));
        assert_eq!(parse("RELOAD 133301038"), Ok(GroupId(133_301_038)));
        for refused in ["reload", "reload x", "reload 133301038 6"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn group_suite_takes_a_group_and_a_suite_id() {
        let parse = |line: &str| group_suite_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {GROUP_USAGE}"));

        assert_eq!(parse("suite 133004441 1"), Ok((GroupId(133_004_441), 1)));
        assert_eq!(parse("SUITE 133004441 3"), Ok((GroupId(133_004_441), 3)));
        for refused in [
            "suite",
            "suite 133004441",
            "suite x 1",
            "suite 133004441 x",
            "suite 133004441 -1",
            "suite 133004441 1 2",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn worktop_reads_a_gadget_entity_id_by_its_category_else_a_config_id() {
        let parse = |line: &str| worktop_args(&tokenize(line).unwrap());
        let usage = Err(format!("usage: {WORKTOP_USAGE}"));
        let gadget = EntityId::new(EntityCategory::Gadget, 42).unwrap();
        let monster = EntityId::new(EntityCategory::Monster, 42).unwrap();

        assert_eq!(
            parse("441004 177"),
            Ok((WorktopRef::Config(ConfigId(441_004)), 177))
        );
        assert_eq!(
            parse(&format!("{} 177", gadget.raw())),
            Ok((WorktopRef::Entity(gadget), 177))
        );
        assert_eq!(
            parse(&format!("{} 177", monster.raw())),
            Ok((WorktopRef::Config(ConfigId(monster.raw())), 177))
        );
        for refused in [
            "",
            "441004",
            "x 177",
            "441004 x",
            "441004 -1",
            "441004 177 1",
        ] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }

    #[test]
    fn leveltag_and_dungeon_take_one_id() {
        let parse = |line: &str| one_id(&tokenize(line).unwrap(), DUNGEON_USAGE);
        let usage = Err(format!("usage: {DUNGEON_USAGE}"));

        assert_eq!(parse("10953"), Ok(10_953));
        for refused in ["", "10953 1", "abyss", "-2"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }
}
