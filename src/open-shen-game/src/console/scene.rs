//! The custom `suite`, `leveltag` and `dungeon` commands, official GM ones on the target's scene.

use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, World, WorldOwner};
use open_shen_types::{DungeonId, GroupId};
use open_shen_world_group::api::find_group;
use open_shen_world_group::suite::add_extra_suite;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::LevelTagId;
use open_shen_world_scene::tags::change_level_tag;

pub(super) const SUITE_USAGE: &str = "suite <group_id> <suite_id>";
pub(super) const LEVEL_TAG_USAGE: &str = "leveltag <level_tag_id>";
pub(super) const DUNGEON_USAGE: &str = "dungeon <dungeon_id>";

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

fn suite_args(args: &[String]) -> Result<(GroupId, u32), String> {
    let usage = || format!("usage: {SUITE_USAGE}");
    let [group, suite] = args else {
        return Err(usage());
    };

    let group = group.parse().map(GroupId).map_err(|_| usage())?;
    let suite = suite.parse().map_err(|_| usage())?;

    Ok((group, suite))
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
    fn leveltag_and_dungeon_take_one_id() {
        let parse = |line: &str| one_id(&tokenize(line).unwrap(), DUNGEON_USAGE);
        let usage = Err(format!("usage: {DUNGEON_USAGE}"));

        assert_eq!(parse("10953"), Ok(10_953));
        for refused in ["", "10953 1", "abyss", "-2"] {
            assert_eq!(parse(refused), usage, "{refused}");
        }
    }
}
