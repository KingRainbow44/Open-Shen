//! `lockpoint`, `openstate` and `daily`: undo map unlocks, set open states, run the daily reset.

use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, Reply, TargetRule, Text, arg, command, literal, player, text,
};
use open_shen_ecs::prelude::{Entity, GameData, World, WorldCommand, WorldExec, target_uid};
use open_shen_types::{PointId, SceneId};

use crate::basic::daily::force_refresh;
use crate::basic::open_state::{self, OpenStateId};
use crate::scene_progress::relock_points;

pub(super) fn lockpoint() -> WorldCommand {
    let lock: WorldExec = lock;
    let points = ArgType::repeat(ArgType::lookup(LookupKey::Point), 1);

    // The game's point lookup reads the scene from the argument named `scene`.
    command("lockpoint", "command.lockpoint")
        .summary("Lock scene points again, as before an unlock, until a quest opens them.")
        .target(TargetRule::Online)
        .then(player().then(
            arg("scene", ArgType::lookup(LookupKey::Scene)).then(arg("points", points).runs(lock)),
        ))
}

pub(super) fn openstate() -> WorldCommand {
    let open_all: WorldExec = open_all;
    let reset: WorldExec = reset;
    let set: WorldExec = set;

    command("openstate", "command.openstate")
        .summary("Set an open state, open every one, or go back to what a fresh login opens.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(literal("all").value().runs(open_all))
                .then(literal("reset").value().runs(reset))
                .then(
                    arg("open_state", ArgType::lookup(LookupKey::OpenState))
                        .runs(set)
                        .optional(arg("value", ArgType::int(0, i64::from(u32::MAX)))),
                ),
        )
}

pub(super) fn daily() -> WorldCommand {
    let refresh: WorldExec = refresh;

    command("daily", "command.daily")
        .summary("Run a player's daily reset now, even before a saved reset on a later day.")
        .target(TargetRule::Online)
        .then(literal("refresh").then(player().runs(refresh)))
}

/// A quest's own unlock still opens the points again.
fn lock(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let scene = SceneId(args.id("scene")?);
    let mut points: Vec<PointId> = args.ids("points")?.into_iter().map(PointId).collect();
    points.sort_unstable();
    points.dedup();

    let dropped = relock_points(world, player, scene, &points).map_err(|point| {
        Failure::refused(format!(
            "Point {point} of scene {scene} is unknown or open from the start, so it cannot be \
             locked."
        ))
    })?;

    let line = text!("Locked {dropped:value} of the ", dropped)
        .counted(points.len() as i64, "point", "points")
        .append(text!(" given in scene {scene:value}.", scene));

    Ok(Reply::success(line))
}

/// Opens what the early quests would, so the rest of the game is reachable without them.
fn open_all(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    let data = world.resource::<GameData>().0.clone();
    let rows = &data.avatar().open_states;
    let states = rows.iter().map(|row| (OpenStateId(row.id), 1));
    open_state::set_many(world, player, states);

    let line = Text::new()
        .plain("Opened ")
        .counted(rows.len() as i64, "open state", "open states")
        .append(text!(" for player {uid:player}.", uid));

    Ok(Reply::success(line))
}

fn reset(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    let open = open_state::reset(world, player);

    let line = text!(
        "Reset the open states of player {uid:player} to a fresh login's, with ",
        uid
    )
    .counted(open as i64, "state", "states")
    .plain(" open.");

    Ok(Reply::success(line))
}

fn set(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let (id, value) = (args.id("open_state")?, args.u32_or("value", 1)?);
    let uid = target_uid(world, player)?;
    open_state::set(world, player, OpenStateId(id), value);

    Ok(Reply::success(text!(
        "Set open state {id:value} of player {uid:player} to {value:value}.",
        id,
        uid,
        value
    )))
}

/// For a save whose reset a `time shift` then `time reset` left on a later day.
fn refresh(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    let uid = target_uid(world, player)?;
    force_refresh(world, player)
        .ok_or_else(|| Failure::not_found(format!("Player {uid} has no daily reset to run.")))?;

    Ok(Reply::success(text!(
        "Ran the daily reset of player {uid:player}.",
        uid
    )))
}

#[cfg(test)]
mod tests {
    use open_shen_commands::ArgValue;

    use super::*;
    use crate::basic::testing::Harness;
    use crate::scene_progress::tests::{TEYVAT, WAYPOINT};
    use crate::scene_progress::{is_point_unlocked, unlock_point};

    fn points(ids: &[u32]) -> Args {
        let ids = ids.iter().map(|id| ArgValue::Id(*id)).collect();
        let args = [
            ("scene", ArgValue::Id(TEYVAT.0)),
            ("points", ArgValue::List(ids)),
        ];

        args.into_iter().collect()
    }

    #[test]
    fn lockpoint_counts_each_point_once_and_refuses_an_unknown_one() {
        let mut harness = Harness::spawned();
        let player = harness.player;
        unlock_point(&mut harness.world, player, TEYVAT, WAYPOINT);
        let list = points(&[WAYPOINT.0, WAYPOINT.0]);

        let locked = lock(&mut harness.world, player, &list).map(|reply| reply.lines[0].to_plain());
        let again = lock(&mut harness.world, player, &list).map(|reply| reply.lines[0].to_plain());
        let unknown = lock(&mut harness.world, player, &points(&[WAYPOINT.0, 404]));

        assert_eq!(locked.unwrap(), "Locked 1 of the 1 point given in scene 3.");
        assert_eq!(again.unwrap(), "Locked 0 of the 1 point given in scene 3.");
        assert!(!is_point_unlocked(&harness.world, player, TEYVAT, WAYPOINT));
        assert_eq!(
            unknown.unwrap_err().text.to_plain(),
            "Point 404 of scene 3 is unknown or open from the start, so it cannot be locked."
        );
    }
}
