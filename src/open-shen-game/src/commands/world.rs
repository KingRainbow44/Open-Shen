//! A plugin's command routed here: its canonical words parse again with the target supplied.

use open_shen_commands::{
    Caller, CommandTree, Context, Failure, HelpLayout, ParseError, Parsed, PlayerSpec,
    TargetSource, render,
};
use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, World};
use open_shen_resources::{Lang, ResourcePack};
use open_shen_transport::admin::CustomOp;
use open_shen_types::{PermissionSet, Uid};

use super::handle::NoPlayers;
use super::handler::Handler;
use super::lookup::PackLookup;
use crate::multi::ServerCalls;

/// Runs `op` on `player` with the handler `tree` parses it to.
///
/// An error is the reply's text.
/// A matching hash means a frontend with this tree checked the grants and wrote ids.
pub(crate) fn run(
    world: &mut World,
    player: Entity,
    tree: &CommandTree<Handler>,
    op: &CustomOp,
) -> Result<Vec<String>, String> {
    if op.tree_hash != tree.flatten().hash() {
        let game = world.get_resource::<ServerCalls>().map_or_else(
            || "This game".to_owned(),
            |calls| format!("Game {}", calls.server_id().get()),
        );
        return Err(format!(
            "{game} runs another version of the {} command. Try again once every game runs the \
             same build.",
            tree.name()
        ));
    }

    let uid = uid_of(world, player).map_err(|failure| failure.text.to_plain())?;
    let data = world.resource::<GameData>().0.clone();
    let parsed = canonical(tree, &op.args, uid, &data).map_err(|error| error.kind.to_string())?;

    let Handler::World(exec) = *tree.run(parsed.run) else {
        return Err(format!("{} does not run on a world.", tree.name()));
    };

    let reply = exec(world, player, &parsed.args).map_err(|failure| failure.text.to_plain())?;

    Ok(render::plain(&reply))
}

/// Parses a routed op's canonical words with `uid` supplied as the target.
pub(crate) fn canonical(
    tree: &CommandTree<Handler>,
    args: &[String],
    uid: Uid,
    pack: &ResourcePack,
) -> Result<Parsed, ParseError> {
    let lookup = PackLookup::new(pack, Lang::En);
    let all = PermissionSet::all();
    let cx = Context {
        caller: Caller::Operator,
        permissions: &all,
        target: TargetSource::Supplied(PlayerSpec::Uid(uid)),
        lookup: &lookup,
        players: &NoPlayers,
        help: HelpLayout::Unpaged,
    };

    let line = std::iter::once(tree.name())
        .chain(args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

    tree.parse(&line, &cx)
}

pub(crate) fn uid_of(world: &World, player: Entity) -> Result<Uid, Failure> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);

    uid.ok_or_else(|| Failure::internal("The target is no player."))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_commands::{
        ArgType, Args, CommandRegistry, Failure, Reply, TargetRule, arg, command, player,
    };
    use open_shen_ecs::prelude::{WorldExec, spawn_player};
    use open_shen_resources::ResourcePack;
    use open_shen_types::Uid;

    use super::*;

    const UID: Uid = Uid(100_000_001);

    fn snow(_: &mut World, _: Entity, args: &Args) -> Result<Reply, Failure> {
        let depth = args.u32("depth")?;
        match depth {
            0 => Err(Failure::invalid("Snow needs a depth above 0.")),
            depth => Ok(Reply::success(format!("Snowed {depth} cm."))),
        }
    }

    fn trees() -> CommandRegistry<Handler> {
        let exec: WorldExec = snow;
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(player().then(arg("depth", ArgType::int(0, 100)).runs(exec)))
            .map_runs(Handler::World);

        CommandRegistry::new(vec![snow]).unwrap()
    }

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(GameData(Arc::new(ResourcePack::for_tests("7.2.0"))));
        let player = spawn_player(&mut world, UID).unwrap();

        (world, player)
    }

    fn ran(op: &CustomOp) -> Result<Vec<String>, String> {
        let (mut world, player) = world();
        let trees = trees();

        run(&mut world, player, &trees.commands()[0], op)
    }

    fn snow_op(args: &[&str], tree_hash: u64) -> CustomOp {
        CustomOp {
            name: "snow".to_owned(),
            args: args.iter().map(|word| (*word).to_owned()).collect(),
            tree_hash,
            ..CustomOp::default()
        }
    }

    #[test]
    fn a_world_command_runs_its_canonical_words_on_the_target() {
        let hash = trees().commands()[0].flatten().hash();

        assert_eq!(
            ran(&snow_op(&["30"], hash)),
            Ok(vec!["Snowed 30 cm.".to_owned()])
        );
    }

    #[test]
    fn a_world_command_answers_its_failure_and_a_bad_line() {
        let hash = trees().commands()[0].flatten().hash();

        assert_eq!(
            ran(&snow_op(&["0"], hash)),
            Err("Snow needs a depth above 0.".to_owned())
        );
        assert!(ran(&snow_op(&["deep"], hash)).is_err());
    }

    #[test]
    fn a_tree_another_build_hashed_or_none_sent_is_refused_before_it_runs() {
        for hash in [7, 0] {
            let refused = ran(&snow_op(&["30"], hash)).unwrap_err();

            assert!(
                refused.starts_with("This game runs another version of the snow command."),
                "{hash}"
            );
        }
    }
}
