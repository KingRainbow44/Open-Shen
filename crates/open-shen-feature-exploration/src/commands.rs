//! `grouplink` and `areaexplore`: a player's group link bundles and an area's explore points.

use open_shen_commands::text::thousands;
use open_shen_commands::{
    ArgType, Args, Failure, LookupKey, NodeDef, Reply, TargetRule, arg, command, literal, player,
    text,
};
use open_shen_ecs::prelude::{Entity, PlayerUid, World, WorldCommand, WorldExec, WorldOwner};
use open_shen_types::Uid;

use crate::city::explore::{GmExplore, GmExploreError, set_points_by_gm};
use crate::open_world::group_link;

type Node = NodeDef<WorldExec>;

const AMOUNT_HINT: &str = "<points>|<percent>%";

pub(crate) fn grouplink() -> WorldCommand {
    let activity: Node = arg("activity", ArgType::lookup(LookupKey::Activity));
    let force: Node = literal("force").value().runs(unregister);

    command::<WorldExec>("grouplink", "command.grouplink")
        .summary("Drive the group link bundles of a player in their own world.")
        .target(TargetRule::Online)
        .then(
            literal("register")
                .summary("Register a bundle under an open activity, asking for its groups.")
                .then(player().then(bundle().then(activity.runs(register)))),
        )
        .then(
            literal("unregister")
                .summary("Drop a bundle and its groups; force unloads them at once.")
                .then(player().then(held_bundle().runs(unregister).then(force))),
        )
        .then(
            literal("activate")
                .summary("Activate a registered bundle.")
                .then(player().then(bundle().runs(activate))),
        )
        .then(
            literal("finish")
                .summary("Finish a registered bundle, paying its reward.")
                .then(player().then(held_bundle().runs(finish))),
        )
        .then(
            literal("clear")
                .summary("Unregister every bundle and wipe the record.")
                .then(player().runs(clear)),
        )
}

pub(crate) fn areaexplore() -> WorldCommand {
    // Points need no total row, so an id passes and `set_points_by_gm` checks it.
    let area: Node = arg("area", ArgType::lookup_unchecked(LookupKey::ExploreArea));
    let amount: Node = arg("amount", ArgType::word(AMOUNT_HINT));

    command::<WorldExec>("areaexplore", "command.areaexplore")
        .summary("Set the explore points or percent of a level 1 area of a player's scene.")
        .target(TargetRule::Online)
        .then(player().then(area.then(amount.runs(set_explore))))
}

fn bundle() -> Node {
    arg("bundle", ArgType::lookup(LookupKey::GroupLink))
}

/// A bundle with no row can still be held, and unregister and finish clear such a one.
fn held_bundle() -> Node {
    arg("bundle", ArgType::lookup_unchecked(LookupKey::GroupLink))
}

/// The bundles are the world owner's, so a guest is refused.
fn owner(world: &World, player: Entity) -> Result<Uid, Failure> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);
    let uid = uid.ok_or_else(|| Failure::not_found("The target is not a player."))?;
    if world
        .get_resource::<WorldOwner>()
        .is_none_or(|owner| owner.uid != uid)
    {
        return Err(Failure::refused(format!(
            "Player {uid} is not in their own world. Group link bundles belong to the world owner."
        )));
    }

    Ok(uid)
}

fn register(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    owner(world, player)?;
    let bundle = args.id("bundle")?;
    if !group_link::register(world, player, bundle, args.id("activity")?) {
        return Err(Failure::refused(format!(
            "Group link bundle {bundle} was not registered. Its activity must be open, and the \
             player must not hold it already."
        )));
    }

    Ok(Reply::success(text!(
        "Registered group link bundle {bundle:value}.",
        bundle
    )))
}

fn unregister(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    owner(world, player)?;
    let bundle = args.id("bundle")?;
    if !group_link::unregister(world, player, bundle, args.has("force")) {
        return Err(not_held(bundle));
    }

    Ok(Reply::success(text!(
        "Unregistered group link bundle {bundle:value}.",
        bundle
    )))
}

fn activate(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    owner(world, player)?;
    let bundle = args.id("bundle")?;
    if !group_link::activate(world, player, bundle) {
        return Err(Failure::refused(format!(
            "Group link bundle {bundle} was not activated. It must be registered and not active \
             yet."
        )));
    }

    Ok(Reply::success(text!(
        "Activated group link bundle {bundle:value}.",
        bundle
    )))
}

fn finish(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    owner(world, player)?;
    let bundle = args.id("bundle")?;
    if !group_link::finish(world, player, bundle) {
        return Err(not_held(bundle));
    }

    Ok(Reply::success(text!(
        "Finished group link bundle {bundle:value}.",
        bundle
    )))
}

fn clear(world: &mut World, player: Entity, _: &Args) -> Result<Reply, Failure> {
    owner(world, player)?;
    group_link::clear(world, player);

    Ok(Reply::success("Cleared every group link bundle."))
}

fn not_held(bundle: u32) -> Failure {
    Failure::refused(format!(
        "Group link bundle {bundle} is not registered for the player."
    ))
}

/// Sets the area's points, which the client reads when a panel asks for them.
fn set_explore(world: &mut World, player: Entity, args: &Args) -> Result<Reply, Failure> {
    let area = args.id("area")?;
    let to = explore_amount(args.str("amount")?)?;
    let points =
        set_points_by_gm(world, player, area, to).map_err(|error| explore_refused(&error))?;

    Ok(Reply::success(text!(
        "Set the explore points of area {area:value} to {points:value}.",
        area,
        points = thousands(i64::from(points))
    )))
}

/// `120` points, or `10%` of the area's total.
fn explore_amount(word: &str) -> Result<GmExplore, Failure> {
    let bad = || {
        Failure::invalid(format!(
            "\"{word}\" is not an amount. Write points as a whole number, or a percent such as 10%."
        ))
    };

    match word.strip_suffix('%') {
        Some(percent) => percent.parse().map(GmExplore::Percent).map_err(|_| bad()),
        None => word.parse().map(GmExplore::Points).map_err(|_| bad()),
    }
}

fn explore_refused(error: &GmExploreError) -> Failure {
    match error {
        GmExploreError::NotHere(area) => Failure::refused(format!(
            "Area {area} is not a level 1 area of the player's current scene."
        )),
        GmExploreError::NoTotal(area) => Failure::not_found(format!(
            "Area {area} has no explore total, so a percent cannot apply to it."
        )),
        GmExploreError::NoRecords => {
            Failure::refused("The player's world keeps no explore records here.")
        }
    }
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{
        Caller, Candidate, CommandRegistry, Context, HelpLayout, Lookup, LookupCx, OnlinePlayer,
        Players, Resolved, TargetSource, render,
    };
    use open_shen_ecs::prelude::WorldKind;
    use open_shen_player_core::team::facts::WorldFacts;
    use open_shen_types::{PermissionSet, SceneId};

    use super::*;
    use crate::testing::{
        AREA_1, CITY_SCENE, GROUP_LINK_ACTIVITY, GROUP_LINK_SCHEDULE, Harness, LINK_BUNDLE, UID,
    };

    /// Any decimal id of any table.
    struct Ids;

    impl Lookup for Ids {
        fn resolve(&self, _: LookupKey, word: &str, _: &LookupCx<'_>) -> Resolved {
            word.parse()
                .map_or(Resolved::None { closest: Vec::new() }, Resolved::One)
        }

        fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
            Vec::new()
        }
    }

    /// No table holds any id.
    struct NoRows;

    impl Lookup for NoRows {
        fn resolve(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Resolved {
            Resolved::None { closest: Vec::new() }
        }

        fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
            Vec::new()
        }
    }

    struct Nobody;

    impl Players for Nobody {
        fn online(&self, _: &str) -> Vec<OnlinePlayer> {
            Vec::new()
        }

        fn known(&self, _: Uid) -> bool {
            false
        }
    }

    fn run(harness: &mut Harness, line: &str) -> Result<Vec<String>, String> {
        run_over(harness, line, &Ids)
    }

    /// `line` parsed by the harness player holding every node, then its handler run on them.
    fn run_over(
        harness: &mut Harness,
        line: &str,
        lookup: &dyn Lookup,
    ) -> Result<Vec<String>, String> {
        replied(harness, line, lookup).map(|reply| render::plain(&reply))
    }

    fn replied(harness: &mut Harness, line: &str, lookup: &dyn Lookup) -> Result<Reply, String> {
        let trees = CommandRegistry::new(vec![grouplink(), areaexplore()]).unwrap();
        let held = PermissionSet::all();
        let cx = Context {
            caller: Caller::Player(UID),
            permissions: &held,
            target: TargetSource::None,
            lookup,
            players: &Nobody,
            help: HelpLayout::Unpaged,
            locale: Default::default(),
        };

        let name = line.split(' ').next().unwrap_or_default();
        let tree = trees.commands().iter().find(|tree| tree.name() == name);
        let tree = tree.expect("a command of this file");
        let parsed = tree
            .parse(line, &cx)
            .map_err(|error| error.kind.to_string())?;
        let exec = tree.run(parsed.run);

        let reply = exec(&mut harness.world, harness.player, &parsed.args);
        reply.map_err(|failure| failure.text.to_plain())
    }

    fn ran(lines: &[&str]) -> Result<Vec<String>, String> {
        Ok(lines.iter().map(|line| (*line).to_owned()).collect())
    }

    #[test]
    fn grouplink_takes_the_verb_then_the_target_then_its_bundle() {
        let mut harness = Harness::new();

        for line in [
            "grouplink register 20160112 2016",
            "grouplink register 20160112 2016 @s",
            "grouplink register @s 20160112",
            "grouplink unregister @s 20160112 now",
            "grouplink activate @s x",
            "grouplink clear",
            "grouplink @s clear",
        ] {
            assert!(run(&mut harness, line).is_err(), "{line}");
        }
    }

    #[test]
    fn grouplink_drives_a_bundle_through_its_verbs() {
        let mut harness = Harness::new();
        harness.open_activity(GROUP_LINK_ACTIVITY, GROUP_LINK_SCHEDULE);

        let register = format!("grouplink REGISTER @s {LINK_BUNDLE} {GROUP_LINK_ACTIVITY}");
        assert_eq!(
            run(&mut harness, &register),
            ran(&["Registered group link bundle 20160112."])
        );
        assert!(
            run(&mut harness, &register)
                .unwrap_err()
                .starts_with("Group link bundle")
        );
        assert_eq!(
            run(&mut harness, "grouplink activate @s 20160112"),
            ran(&["Activated group link bundle 20160112."])
        );
        assert_eq!(
            run(&mut harness, "grouplink unregister @s 20160112 force"),
            ran(&["Unregistered group link bundle 20160112."])
        );
        assert_eq!(
            run(&mut harness, "grouplink unregister @s 20160112"),
            Err("Group link bundle 20160112 is not registered for the player.".to_owned())
        );
        assert_eq!(
            run(&mut harness, "grouplink clear @s"),
            ran(&["Cleared every group link bundle."])
        );
    }

    #[test]
    fn grouplink_acts_only_in_the_targets_own_world() {
        let mut harness = Harness::new();
        let guest_of = WorldOwner { uid: Uid(UID.0 + 1), kind: WorldKind::Big };
        harness.world.insert_resource(guest_of);

        let refused = run(&mut harness, "grouplink clear @s").unwrap_err();

        assert!(
            refused.starts_with("Player 10001 is not in their own world."),
            "{refused}"
        );
    }

    fn in_the_city() -> Harness {
        let mut harness = Harness::new();
        let in_the_city = WorldFacts {
            scene_id: SceneId(CITY_SCENE),
            ..WorldFacts::default()
        };
        harness.world.entity_mut(harness.player).insert(in_the_city);

        harness
    }

    #[test]
    fn areaexplore_takes_the_target_an_area_and_points_or_a_percent() {
        let mut harness = in_the_city();

        assert_eq!(
            run(&mut harness, &format!("areaexplore @s {AREA_1} 1234")),
            ran(&["Set the explore points of area 1 to 1,234."])
        );
        for line in [
            "areaexplore 1 7",
            "areaexplore 1 7 @s",
            "areaexplore @s 1",
            "areaexplore @s 1 7 8",
        ] {
            assert!(run(&mut harness, line).is_err(), "{line}");
        }

        let elsewhere = run(&mut harness, "areaexplore @s 99 7").unwrap_err();
        assert_eq!(
            elsewhere,
            "Area 99 is not a level 1 area of the player's current scene."
        );
    }

    #[test]
    fn areaexplore_styles_the_area_and_its_points_as_values() {
        let mut harness = in_the_city();

        let set = replied(&mut harness, &format!("areaexplore @s {AREA_1} 1234"), &Ids);

        assert_eq!(
            set.unwrap().lines[0],
            text!(
                "Set the explore points of area {area:value} to {points:value}.",
                area = 1,
                points = "1,234"
            )
        );
    }

    #[test]
    fn areaexplore_sets_points_on_an_area_no_total_row_lists() {
        let mut harness = in_the_city();

        assert_eq!(
            run_over(&mut harness, &format!("areaexplore @s {AREA_1} 7"), &NoRows),
            ran(&["Set the explore points of area 1 to 7."])
        );
    }

    #[test]
    fn an_explore_amount_is_whole_points_or_a_percent() {
        assert_eq!(explore_amount("120"), Ok(GmExplore::Points(120)));
        assert_eq!(explore_amount("10%"), Ok(GmExplore::Percent(10)));
        for word in ["x", "%", "10%%", "-1", "1.5"] {
            assert!(explore_amount(word).is_err(), "{word}");
        }
    }
}
