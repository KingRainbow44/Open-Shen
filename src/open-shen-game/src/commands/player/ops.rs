//! Stock ops on one online player: teleport, props, the map, godmode, healing and kicking.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, LookupKey, Position, TargetRule, arg, command, literal,
    player,
};
use open_shen_transport::admin::{
    AdminOp, GodmodeOp, HealOp, KickOp, SetPropOp, TeleportOp, TeleportToPlayerOp,
    UnlockMapCategory, UnlockMapOp, admin_op,
};

use crate::commands::line::handler::Handler;
use crate::commands::lookup::choices::{player_prop, player_prop_of};
use crate::commands::stock_op;

pub(in crate::commands) fn tp() -> CommandDef<Handler> {
    let scene = arg("scene", ArgType::lookup(LookupKey::Scene));

    command("tp", "command.tp")
        .alias("teleport")
        .summary("Teleport a player to another player, a position or a scene's born point.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(arg("location", ArgType::Location).runs(Handler::Op(teleport_op)))
                .then(literal("scene").then(scene.runs(Handler::Op(born_op)))),
        )
}

pub(in crate::commands) fn prop() -> CommandDef<Handler> {
    command("prop", "command.setprop")
        .alias("setprop")
        .summary("Set one of a player's properties.")
        .target(TargetRule::Online)
        .then(
            player().then(
                arg("prop", player_prop()).then(
                    arg("value", ArgType::int(i64::MIN, i64::MAX)).runs(Handler::Op(prop_op)),
                ),
            ),
        )
}

pub(in crate::commands) fn unlockmap() -> CommandDef<Handler> {
    let category = |name, summary, build| {
        literal(name)
            .value()
            .summary(summary)
            .runs(Handler::Op(build))
    };

    command("unlockmap", "command.unlockmap")
        .summary("Unlock every waypoint, area and map fog for a player, or one category of them.")
        .target(TargetRule::Online)
        .then(
            player()
                .runs(Handler::Op(unlock_map_op))
                .then(category(
                    "waypoints",
                    "Unlock the waypoints only.",
                    unlock_waypoints_op,
                ))
                .then(
                    category(
                        "statues",
                        "Unlock the statues, the areas and the map fog.",
                        unlock_statues_op,
                    )
                    .alias("regions"),
                )
                .then(category(
                    "domains",
                    "Unlock the domain entrances only.",
                    unlock_domains_op,
                ))
                .then(category(
                    "world",
                    "Unlock the waypoints, statues and domains, with the areas and map fog.",
                    unlock_world_op,
                )),
        )
}

pub(in crate::commands) fn godmode() -> CommandDef<Handler> {
    command("godmode", "command.godmode")
        .alias("god")
        .summary("Make a player's avatars take no damage, or end it.")
        .target(TargetRule::Online)
        .then(
            player()
                .then(literal("on").value().runs(Handler::Op(godmode_on_op)))
                .then(literal("off").value().runs(Handler::Op(godmode_off_op))),
        )
}

pub(in crate::commands) fn heal() -> CommandDef<Handler> {
    command("heal", "command.heal")
        .alias("h")
        .summary("Revive a player's field team and refill its HP.")
        .target(TargetRule::Online)
        .then(player().runs(Handler::Op(heal_op)))
}

pub(in crate::commands) fn kick() -> CommandDef<Handler> {
    command("kick", "command.kick")
        .summary("Disconnect a player.")
        .target(TargetRule::Online)
        .then(player().runs(Handler::Op(kick_op)))
}

/// Scene 0 travels as "the current scene"; a player as their uid, for the target's game to read.
fn teleport_op(args: &Args) -> Result<AdminOp, Failure> {
    let op = match args.position("location")? {
        Position::Player(uid) => admin_op::Op::TeleportToPlayer(TeleportToPlayerOp {
            to_uid: uid.0,
            ..TeleportToPlayerOp::default()
        }),
        position @ Position::Axes { scene, .. } => {
            let Some([x, y, z]) = position.absolute() else {
                return Err(Failure::internal(
                    "The position still holds ~, which the line path resolves before tp.",
                ));
            };
            admin_op::Op::Teleport(TeleportOp {
                scene_id: scene.unwrap_or(0),
                x,
                y,
                z,
                ..TeleportOp::default()
            })
        }
    };

    Ok(stock_op(op))
}

fn born_op(args: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Teleport(TeleportOp {
        scene_id: args.id("scene")?,
        born: true,
        ..TeleportOp::default()
    })))
}

fn prop_op(args: &Args) -> Result<AdminOp, Failure> {
    let choice = args.str("prop")?;
    let prop = player_prop_of(choice)
        .ok_or_else(|| Failure::internal(format!("{choice} is not a player property.")))?;

    Ok(stock_op(admin_op::Op::SetProp(SetPropOp {
        prop: prop.name().to_owned(),
        value: args.i64("value")?,
        ..SetPropOp::default()
    })))
}

fn unlock_map_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(unlock_map(UnlockMapCategory::ALL))
}

fn unlock_waypoints_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(unlock_map(UnlockMapCategory::WAYPOINTS))
}

fn unlock_statues_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(unlock_map(UnlockMapCategory::STATUES))
}

fn unlock_domains_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(unlock_map(UnlockMapCategory::DOMAINS))
}

fn unlock_world_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(unlock_map(UnlockMapCategory::WORLD))
}

fn unlock_map(category: UnlockMapCategory) -> AdminOp {
    stock_op(admin_op::Op::UnlockMap(UnlockMapOp {
        category,
        ..UnlockMapOp::default()
    }))
}

fn godmode_on_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(godmode_op(true))
}

fn godmode_off_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(godmode_op(false))
}

fn godmode_op(on: bool) -> AdminOp {
    stock_op(admin_op::Op::Godmode(GodmodeOp {
        on,
        ..GodmodeOp::default()
    }))
}

fn heal_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Heal(HealOp::default())))
}

fn kick_op(_: &Args) -> Result<AdminOp, Failure> {
    Ok(stock_op(admin_op::Op::Kick(KickOp::default())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{LUMINE, op, refused, suggested};

    fn teleport(x: f32, y: f32, z: f32, scene_id: u32) -> admin_op::Op {
        admin_op::Op::Teleport(TeleportOp { scene_id, x, y, z, ..TeleportOp::default() })
    }

    fn set(prop: &str, value: i64) -> admin_op::Op {
        admin_op::Op::SetProp(SetPropOp {
            prop: prop.to_owned(),
            value,
            ..SetPropOp::default()
        })
    }

    #[test]
    fn tp_takes_the_target_a_position_and_an_optional_scene() {
        assert_eq!(op(tp(), "tp @s 1 2.5 -3"), teleport(1.0, 2.5, -3.0, 0));
        assert_eq!(op(tp(), "teleport @s 1 2 3 5"), teleport(1.0, 2.0, 3.0, 5));
        assert!(refused(tp(), "tp 1 2 3").starts_with("Error: "));
        assert!(refused(tp(), "tp @s 1 2 inf").starts_with("Error: "));
    }

    #[test]
    fn tp_scene_takes_only_the_scene_and_leaves_the_coordinate_form_alone() {
        let born = |scene_id| {
            admin_op::Op::Teleport(TeleportOp { scene_id, born: true, ..TeleportOp::default() })
        };

        assert_eq!(op(tp(), "tp @s scene 3"), born(3));
        assert_eq!(op(tp(), "teleport Lumine SCENE 5"), born(5));
        assert_eq!(op(tp(), "tp @s 1 2 3 3"), teleport(1.0, 2.0, 3.0, 3));
        for line in [
            "tp @s scene",
            "tp @s scene 3 1",
            "tp @s 1 scene 3",
            "tp scene 3",
        ] {
            assert!(refused(tp(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn completion_after_the_target_offers_scene_beside_the_players_and_a_tilde() {
        assert_eq!(suggested(tp(), "tp @s "), ["Me", "Lumine", "~", "scene"]);
    }

    #[test]
    fn tp_to_a_player_carries_their_uid_for_the_targets_game() {
        let to_lumine = TeleportToPlayerOp { to_uid: LUMINE.0, ..TeleportToPlayerOp::default() };

        assert_eq!(
            op(tp(), "tp @s Lumine"),
            admin_op::Op::TeleportToPlayer(to_lumine)
        );
    }

    #[test]
    fn tp_refuses_two_coordinates_and_a_scene_after_a_player() {
        assert!(refused(tp(), "tp @s 1 2").starts_with("Error: A position is one player"));
        assert!(refused(tp(), "tp @s Lumine 3").starts_with("Error: A scene may only follow"));
    }

    #[test]
    fn a_relative_position_never_reaches_the_op_unresolved() {
        assert!(refused(tp(), "tp @s ~ ~10 ~").starts_with("Error: "));
    }

    #[test]
    fn prop_takes_the_name_with_or_without_its_prefix() {
        assert_eq!(
            op(prop(), "prop @s PROP_PLAYER_LEVEL 60"),
            set("PLAYER_LEVEL", 60)
        );
        assert_eq!(
            op(prop(), "setprop @s player_level -1"),
            set("PLAYER_LEVEL", -1)
        );
        assert!(refused(prop(), "prop @s PROP_NOT_A_PROP 1").starts_with("Error: "));
        assert!(refused(prop(), "prop PLAYER_LEVEL 60").starts_with("Error: "));
    }

    #[test]
    fn godmode_takes_the_target_then_on_or_off_in_any_case() {
        let god = |on| admin_op::Op::Godmode(GodmodeOp { on, ..GodmodeOp::default() });

        assert_eq!(op(godmode(), "godmode @s on"), god(true));
        assert_eq!(op(godmode(), "god @s OFF"), god(false));
        assert!(refused(godmode(), "godmode on").starts_with("Error: "));
        assert!(refused(godmode(), "godmode @s maybe").starts_with("Error: "));
    }

    #[test]
    fn unlockmap_takes_an_optional_category_after_the_target() {
        let unlock =
            |category| admin_op::Op::UnlockMap(UnlockMapOp { category, ..UnlockMapOp::default() });

        assert_eq!(
            op(unlockmap(), "unlockmap @s"),
            unlock(UnlockMapCategory::ALL)
        );
        assert_eq!(
            op(unlockmap(), "unlockmap @s waypoints"),
            unlock(UnlockMapCategory::WAYPOINTS)
        );
        assert_eq!(
            op(unlockmap(), "unlockmap @s statues"),
            unlock(UnlockMapCategory::STATUES)
        );
        assert_eq!(
            op(unlockmap(), "unlockmap @s REGIONS"),
            unlock(UnlockMapCategory::STATUES)
        );
        assert_eq!(
            op(unlockmap(), "unlockmap @s domains"),
            unlock(UnlockMapCategory::DOMAINS)
        );
        assert_eq!(
            op(unlockmap(), "unlockmap @s world"),
            unlock(UnlockMapCategory::WORLD)
        );
        for line in [
            "unlockmap",
            "unlockmap @s chests",
            "unlockmap @s world domains",
        ] {
            assert!(refused(unlockmap(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn the_player_ops_without_arguments_take_only_the_target() {
        assert_eq!(op(heal(), "h @s"), admin_op::Op::Heal(HealOp::default()));
        assert_eq!(
            op(kick(), "kick Lumine"),
            admin_op::Op::Kick(KickOp::default())
        );
        for (command, line) in [(heal(), "heal"), (kick(), "kick @s now")] {
            assert!(refused(command, line).starts_with("Error: "), "{line}");
        }
    }
}
