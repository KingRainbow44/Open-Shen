//! A plugin's command routed here: its words parse again with the target supplied.

use open_shen_commands::reader::quote;
use open_shen_commands::{
    Caller, CommandTree, Context, Failure, HelpLayout, ParseError, Parsed, PlayerSpec, Reply,
    TargetSource,
};
use open_shen_ecs::prelude::{Entity, GameData, PlayerUid, World};
use open_shen_i18n::Locale;
use open_shen_resources::{Lang, ResourcePack};
use open_shen_transport::admin::CustomOp;
use open_shen_types::{PermissionSet, Uid};

use super::NoPlayers;
use super::handler::Handler;
use crate::commands::lookup::PackLookup;
use crate::multi::ServerCalls;

/// Runs `op` on `player` with the handler `tree` parses it to, reading names in `lang`.
///
/// `hash` is `tree`'s own. An error is the reply's text.
pub(crate) fn run(
    world: &mut World,
    player: Entity,
    tree: &CommandTree<Handler>,
    hash: u64,
    op: &CustomOp,
    lang: Lang,
    caller: Caller,
) -> Result<Reply, String> {
    let uid = uid_of(world, player).map_err(|failure| failure.text.to_plain())?;
    let data = world.resource::<GameData>().0.clone();
    let locale = Locale::from(lang);
    let parsed = parse(tree, hash, op, uid, &data, lang)
        .map_err(|error| refusal(world, tree, hash, op, &error, locale))?;
    let args = parsed.args.with_caller(caller);

    match *tree.run(parsed.run) {
        Handler::World(exec) => {
            exec(world, player, &args).map_err(|failure| failure.text.to_plain())
        }
        #[cfg(feature = "plugins")]
        Handler::Plugin(command) => crate::plugin::run_world_command(world, player, command, &args),
        _ => {
            let name = [("command", tree.name().into())];
            Err(locale.format("command-world-not-on-a-world", &name))
        }
    }
}

/// The parse error, and which game runs another version when another build sent the line.
fn refusal(
    world: &World,
    tree: &CommandTree<Handler>,
    hash: u64,
    op: &CustomOp,
    error: &ParseError,
    locale: Locale,
) -> String {
    let error = error.kind.message(locale);
    if op.tree_hash == 0 || op.tree_hash == hash {
        return error;
    }

    let command = ("command", tree.name().into());
    let version = match world.get_resource::<ServerCalls>() {
        Some(calls) => {
            let game = ("game", calls.server_id().get().to_string().into());
            locale.format("command-world-other-version-on-game", &[game, command])
        }
        None => locale.format("command-world-other-version-here", &[command]),
    };

    format!("{error} {version}")
}

/// Parses `op` with `uid` supplied as the target, in `lang`; `hash` is `tree`'s own.
///
/// The sender's canonical words count only when it parsed with this tree, else its typed ones do.
pub(crate) fn parse(
    tree: &CommandTree<Handler>,
    hash: u64,
    op: &CustomOp,
    uid: Uid,
    pack: &ResourcePack,
    lang: Lang,
) -> Result<Parsed, ParseError> {
    let words = match op.tree_hash {
        sent if sent == hash && !op.canonical.is_empty() => op.canonical.clone(),
        // A frontend with no tree sends its words plain, so we quote what needs it.
        0 => op.args.iter().map(|word| quote(word, false)).collect(),
        _ => op.args.clone(),
    };
    let lookup = PackLookup::new(pack, lang);
    let all = PermissionSet::all();
    let cx = Context {
        caller: Caller::Operator,
        permissions: &all,
        target: TargetSource::Supplied(PlayerSpec::Uid(uid)),
        lookup: &lookup,
        players: &NoPlayers,
        help: HelpLayout::Unpaged,
        locale: Locale::from(lang),
    };

    let line = std::iter::once(tree.name().to_owned())
        .chain(words)
        .collect::<Vec<_>>()
        .join(" ");

    tree.parse(&line, &cx)
}

pub(crate) fn uid_of(world: &World, player: Entity) -> Result<Uid, Failure> {
    let uid = world.get::<PlayerUid>(player).map(|uid| uid.0);

    uid.ok_or_else(|| Failure::internal("The target is not a player."))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_commands::{
        ArgType, Args, CommandRegistry, Failure, Reply, Status, TargetRule, Text, arg, command,
        player, text,
    };
    use open_shen_ecs::prelude::{WorldExec, spawn_player};
    use open_shen_resources::ResourcePack;
    use open_shen_types::Uid;

    use super::*;

    const UID: Uid = Uid(100_000_001);

    fn snow(_: &mut World, _: Entity, args: &Args) -> Result<Reply, Failure> {
        let depth = args.u32("depth")?;
        match (depth, args.str("note")) {
            (0, _) => Err(Failure::invalid("Snow needs a depth above 0.")),
            (depth, Ok(note)) => Ok(Reply::warning(format!("Snowed {depth} cm, {note}."))),
            (depth, Err(_)) => Ok(Reply::success(text!("Snowed {depth:value} cm.", depth))),
        }
    }

    fn trees() -> CommandRegistry<Handler> {
        let exec: WorldExec = snow;
        let depth = arg("depth", ArgType::int(0, 100))
            .optional(arg("note", ArgType::word("<note>")))
            .runs(exec);
        let snow = command("snow", "command.snow")
            .target(TargetRule::Online)
            .then(player().then(depth))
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

        let reply = run(
            &mut world,
            player,
            &trees.commands()[0],
            hash(),
            op,
            Lang::En,
            Caller::Operator,
        )?;

        Ok(reply.lines.iter().map(Text::to_plain).collect())
    }

    fn snow_op(args: &[&str], canonical: &[&str], tree_hash: u64) -> CustomOp {
        let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();

        CustomOp {
            name: "snow".to_owned(),
            args: words(args),
            tree_hash,
            canonical: words(canonical),
            ..CustomOp::default()
        }
    }

    fn hash() -> u64 {
        trees().commands()[0].flatten().hash()
    }

    fn snowed(text: &str) -> Result<Vec<String>, String> {
        Ok(vec![text.to_owned()])
    }

    #[test]
    fn a_world_command_runs_the_canonical_words_of_a_sender_with_its_tree() {
        assert_eq!(
            ran(&snow_op(&["deep"], &["30"], hash())),
            snowed("Snowed 30 cm.")
        );
    }

    #[test]
    fn a_world_command_keeps_the_styles_and_status_of_its_reply() {
        let (mut world, player) = world();
        let trees = trees();
        let tree = &trees.commands()[0];
        let (plain, noted) = (
            snow_op(&["30"], &["30"], hash()),
            snow_op(&["30", "wet"], &[], 0),
        );

        let snowed = run(
            &mut world,
            player,
            tree,
            hash(),
            &plain,
            Lang::En,
            Caller::Operator,
        );
        let warned = run(
            &mut world,
            player,
            tree,
            hash(),
            &noted,
            Lang::En,
            Caller::Operator,
        );

        let styled = text!("Snowed {n:value} cm.", n = 30);
        assert_eq!(snowed, Ok(Reply::success(styled)));
        assert_eq!(warned.map(|reply| reply.status), Ok(Status::Warning));
    }

    #[test]
    fn a_world_command_answers_its_failure_and_a_bad_line() {
        assert_eq!(
            ran(&snow_op(&["0"], &["0"], hash())),
            Err("Snow needs a depth above 0.".to_owned())
        );
        assert!(ran(&snow_op(&["deep"], &["deep"], hash())).is_err());
    }

    #[test]
    fn a_line_another_build_or_an_older_one_sent_runs_its_typed_words() {
        for hash in [7, 0] {
            let ran = ran(&snow_op(&["30"], &["99"], hash));

            assert_eq!(ran, snowed("Snowed 30 cm."), "{hash}");
        }
    }

    #[test]
    fn another_builds_typed_words_keep_their_quotes_and_older_plain_words_get_them() {
        assert_eq!(
            ran(&snow_op(&["30", r#""x=5""#], &[], 7)),
            snowed("Snowed 30 cm, x=5.")
        );
        assert_eq!(
            ran(&snow_op(&["30", r#""ab""#], &[], hash())),
            snowed("Snowed 30 cm, ab.")
        );
        assert_eq!(
            ran(&snow_op(&["30", "deep snow"], &[], 0)),
            snowed("Snowed 30 cm, deep snow.")
        );
    }

    #[test]
    fn a_typo_sent_with_no_tree_or_ours_answers_only_its_parse_error() {
        let ours = ran(&snow_op(&["deep"], &[], hash())).unwrap_err();
        let unhashed = ran(&snow_op(&["deep"], &[], 0)).unwrap_err();

        assert_eq!(unhashed, ours);
        assert!(!ours.contains("another version"), "{ours}");
    }

    #[test]
    fn a_line_that_does_not_parse_is_refused_in_the_lines_language() {
        let (mut world, player) = world();
        let trees = trees();
        let tree = &trees.commands()[0];
        let op = snow_op(&["deep"], &[], hash());

        let english = run(
            &mut world,
            player,
            tree,
            hash(),
            &op,
            Lang::En,
            Caller::Operator,
        )
        .unwrap_err();
        let german = run(
            &mut world,
            player,
            tree,
            hash(),
            &op,
            Lang::De,
            Caller::Operator,
        )
        .unwrap_err();

        assert_ne!(german, english);
    }

    #[test]
    fn typed_words_another_build_sent_that_do_not_parse_here_name_the_game() {
        let ours = ran(&snow_op(&["deep"], &[], hash())).unwrap_err();
        let refused = ran(&snow_op(&["deep"], &["30"], 7)).unwrap_err();

        let version = "This game runs another version of the snow command.";
        assert_eq!(
            refused,
            format!("{ours} {version} Try again once every game runs the same build.")
        );
    }

    fn whoami(_: &mut World, _: Entity, args: &Args) -> Result<Reply, Failure> {
        let caller = match args.caller() {
            Caller::Player(uid) => uid.to_string(),
            Caller::Operator => "operator".to_owned(),
        };

        Ok(Reply::success(caller))
    }

    #[test]
    fn a_routed_line_hands_its_handler_the_caller_that_sent_it() {
        let exec: WorldExec = whoami;
        let whoami = command("whoami", "command.whoami")
            .target(TargetRule::Online)
            .then(player().runs(exec))
            .map_runs(Handler::World);
        let trees = CommandRegistry::new(vec![whoami]).unwrap();
        let tree = &trees.commands()[0];
        let (mut world, player) = world();
        let op = CustomOp { name: "whoami".to_owned(), ..CustomOp::default() };

        for (caller, expected) in [
            (Caller::Player(Uid(7)), "7"),
            (Caller::Operator, "operator"),
        ] {
            let reply = run(&mut world, player, tree, 0, &op, Lang::En, caller).unwrap();

            assert_eq!(reply.lines, [Text::from(expected)]);
        }
    }
}
