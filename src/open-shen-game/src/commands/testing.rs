//! Fixtures the command tests share: a stub lookup, two players, worlds and line runners.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::{env, fs, process, thread};

use open_shen_command_dispatch::AccountCall;
use open_shen_commands::{
    Args, Caller, Candidate, CommandDef, Context, HelpLayout, LineOutcome, Lookup, LookupCx,
    LookupKey, OnlinePlayer, PlayerSpec, Players, Resolved, TargetSource, Text, render,
};
use open_shen_ecs::prelude::{
    Entity, GameData, Outbox, PlayerIndex, SignalQueue, WallClock, World, WorldExec, spawn_player,
};
use open_shen_i18n::Locale;
use open_shen_player_core::avatar::{AddNotify, ObtainOutcome, obtain};
use open_shen_player_core::item::BagLimits;
use open_shen_proto::game::ActionReasonType;
use open_shen_resources::{Area, PackDir, ResourcePack, ResourcesConfig};
use open_shen_transport::admin::{ProtoOp, admin_op, flag_node, op_node};
use open_shen_types::{AvatarId, PermissionNode, PermissionSet, SPLIT_COMMANDS, Uid, UnixMillis};

use super::line::handler::{CommandTrees, Handler};
use crate::runtime::testing::copy_dir;

pub(crate) const ME: Uid = Uid(100_000_001);
pub(crate) const LUMINE: Uid = Uid(100_000_002);
pub(crate) const MORA: u32 = 202;
/// The fixture pack's one avatar, which `avatar_world` owns.
pub(crate) const TRAVELLER: u32 = 10000901;
/// A copy of the traveller row that `avatar_pack` adds, so a born player has one to add.
pub(crate) const XINGQIU: u32 = 10000025;

/// Any decimal id of any table, any word of a keyed-by-name one, and Mora by name.
struct Ids;

impl Lookup for Ids {
    fn resolve(&self, key: LookupKey, word: &str, _: &LookupCx<'_>) -> Resolved {
        if key == LookupKey::Item && word.eq_ignore_ascii_case("mora") {
            return Resolved::One(MORA);
        }

        if matches!(key, LookupKey::DropTag | LookupKey::GroupVar) {
            return Resolved::Word(word.into());
        }

        match word.parse() {
            Ok(id) => Resolved::One(id),
            Err(_) => Resolved::None { closest: Vec::new() },
        }
    }

    fn suggest(&self, _: LookupKey, _: &str, _: &LookupCx<'_>) -> Vec<Candidate> {
        Vec::new()
    }
}

/// Me and Lumine.
struct Two;

impl Players for Two {
    fn online(&self, prefix: &str) -> Vec<OnlinePlayer> {
        let all = [(ME, "Me"), (LUMINE, "Lumine")];
        all.into_iter()
            .filter(|(_, name)| name.to_lowercase().starts_with(&prefix.to_lowercase()))
            .map(|(uid, name)| OnlinePlayer { uid, nickname: name.into() })
            .collect()
    }

    fn known(&self, uid: Uid) -> bool {
        [ME, LUMINE].contains(&uid)
    }
}

/// What `line` came to through `command` alone, typed by me holding every node.
pub(crate) enum Ran {
    Op(admin_op::Op),
    Account(AccountCall),
    Proto(ProtoOp),
    /// A world command's handler with the args the target's world would get.
    World(WorldExec, Args),
    /// A local command's args, as this process would run them.
    Local(Args),
    /// The reply's plain lines: a parse error, a refusal, or a builder's failure.
    Refused(Vec<String>),
}

pub(crate) fn run(command: CommandDef<Handler>, line: &str) -> Ran {
    run_as(command, "*", line)
}

/// Me holding `held`, with the stub lookup and players.
fn context(held: &PermissionSet, target: TargetSource) -> Context<'_> {
    Context {
        caller: Caller::Player(ME),
        permissions: held,
        target,
        lookup: &Ids,
        players: &Two,
        help: HelpLayout::Unpaged,
        locale: Locale::EnUs,
    }
}

/// `run` by me holding `held`, a permission set as an account stores it.
pub(crate) fn run_as(command: CommandDef<Handler>, held: &str, line: &str) -> Ran {
    let trees = CommandTrees::new(vec![command]).expect("the command builds");
    let held = PermissionSet::parse(held).expect("a valid set");
    let cx = context(&held, TargetSource::None);

    let dispatch = match trees.run_line(line, &cx) {
        LineOutcome::Run(dispatch) => dispatch,
        LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => {
            return Ran::Refused(render::plain(&reply));
        }
        LineOutcome::Denied(denied) => return Ran::Refused(render::plain(&denied.reply())),
        LineOutcome::SetTarget(_) => panic!("{line} named the target builtin"),
    };

    let args = &dispatch.parsed.args;
    let built = match *dispatch.handler {
        Handler::Op(build) => build(args).map(|op| Ran::Op(op.op.expect("a built op is set"))),
        Handler::Account(build) => build(args).map(Ran::Account),
        Handler::Proto(build) => build(args).map(Ran::Proto),
        Handler::World(exec) => Ok(Ran::World(exec, args.clone())),
        Handler::Local(_) => Ok(Ran::Local(args.clone())),
        other => panic!("{line} runs {other:?}, which builds nothing here"),
    };

    built.unwrap_or_else(|failure| Ran::Refused(render::plain(&failure.reply())))
}

/// What completion inserts at the end of `line` through `command` alone, for me holding every node.
pub(crate) fn suggested(command: CommandDef<Handler>, line: &str) -> Vec<String> {
    let trees = CommandTrees::new(vec![command]).expect("the command builds");
    let held = PermissionSet::all();
    let cx = context(&held, TargetSource::None);
    let found = trees.suggest(line, line.len(), &cx);

    found.items.into_iter().map(|item| item.insert).collect()
}

/// What `line` parses to through `command` alone, typed by me holding every node.
///
/// The reply's first line when it runs nothing, as a world command's line never builds here.
pub(crate) fn parsed(command: CommandDef<Handler>, line: &str) -> Result<Args, String> {
    parsed_with_handler(command, line).map(|(_, args)| args)
}

/// The handler and args `line` parses to through `command`, typed by me holding every node.
///
/// A refusal is the reply's first line.
pub(crate) fn parsed_with_handler(
    command: CommandDef<Handler>,
    line: &str,
) -> Result<(Handler, Args), String> {
    let trees = CommandTrees::new(vec![command]).expect("the command builds");
    let held = PermissionSet::all();
    let first = |lines: Vec<String>| lines.into_iter().next().unwrap_or_default();

    match trees.run_line(line, &context(&held, TargetSource::None)) {
        LineOutcome::Run(dispatch) => Ok((*dispatch.handler, dispatch.parsed.args)),
        LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => {
            Err(first(render::plain(&reply)))
        }
        LineOutcome::Denied(denied) => Err(first(render::plain(&denied.reply()))),
        LineOutcome::SetTarget(_) => panic!("{line} named the target builtin"),
    }
}

/// The target `line` runs on through `commands` with Lumine remembered, else the reply's first line.
pub(crate) fn target_remembering_lumine(
    commands: Vec<CommandDef<Handler>>,
    line: &str,
) -> Result<Option<PlayerSpec>, String> {
    let trees = CommandTrees::new(commands).expect("the commands build");
    let held = PermissionSet::all();
    let remembered = TargetSource::Remembered(PlayerSpec::Uid(LUMINE));
    let first = |lines: Vec<String>| lines.into_iter().next().unwrap_or_default();

    match trees.run_line(line, &context(&held, remembered)) {
        LineOutcome::Run(run) => Ok(run.parsed.target),
        LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => {
            Err(first(render::plain(&reply)))
        }
        LineOutcome::Denied(denied) => Err(first(render::plain(&denied.reply()))),
        LineOutcome::SetTarget(_) => panic!("{line} named the target builtin"),
    }
}

/// What `line` does to `player` through `command`'s world handler, parsed as a frontend would.
///
/// An error is the reply's first line: `Error: ...` from the parse, the bare text from the handler.
pub(crate) fn run_world(
    command: CommandDef<Handler>,
    world: &mut World,
    player: Entity,
    line: &str,
) -> Result<Vec<String>, String> {
    let (handler, args) = parsed_with_handler(command, line)?;
    let Handler::World(exec) = handler else {
        panic!("{line} runs no world handler");
    };

    match exec(world, player, &args) {
        Ok(reply) => Ok(render::plain(&reply)),
        Err(failure) => Err(failure.text.to_plain()),
    }
}

/// `run_world`'s reply lines with their styles.
pub(crate) fn run_world_styled(
    command: CommandDef<Handler>,
    world: &mut World,
    player: Entity,
    line: &str,
) -> Result<Vec<Text>, String> {
    let (handler, args) = parsed_with_handler(command, line)?;
    let Handler::World(exec) = handler else {
        panic!("{line} runs no world handler");
    };

    match exec(world, player, &args) {
        Ok(reply) => Ok(reply.lines),
        Err(failure) => Err(failure.text.to_plain()),
    }
}

/// The op `line` builds.
///
/// Panics with the reply when it builds none.
pub(crate) fn op(command: CommandDef<Handler>, line: &str) -> admin_op::Op {
    match run(command, line) {
        Ran::Op(op) => op,
        Ran::Account(call) => panic!("{line} made the account call {call:?}"),
        Ran::Proto(op) => panic!("{line} made the gate change {op:?}"),
        Ran::World(..) | Ran::Local(_) => panic!("{line} builds no op"),
        Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
    }
}

/// The args `line` hands its world command; panics with the reply when it runs none.
pub(crate) fn world_args(command: CommandDef<Handler>, line: &str) -> Args {
    match run(command, line) {
        Ran::World(_, args) => args,
        Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
        Ran::Op(_) | Ran::Account(_) | Ran::Proto(_) | Ran::Local(_) => {
            panic!("{line} runs nowhere but a world")
        }
    }
}

/// `line` run through its world command on `player`: the reply's plain lines, or the failure.
pub(crate) fn run_on(
    world: &mut World,
    player: Entity,
    command: CommandDef<Handler>,
    line: &str,
) -> Result<String, String> {
    let Ran::World(exec, args) = run(command, line) else {
        panic!("{line} runs nowhere but a world");
    };

    match exec(world, player, &args) {
        Ok(reply) => Ok(render::plain(&reply).join("\n")),
        Err(failure) => Err(failure.text.to_plain()),
    }
}

/// The reply's first line when `line` builds nothing.
pub(crate) fn refused(command: CommandDef<Handler>, line: &str) -> String {
    match run(command, line) {
        Ran::Refused(lines) => lines.into_iter().next().unwrap_or_default(),
        Ran::Op(op) => panic!("{line} built {op:?}"),
        Ran::Account(call) => panic!("{line} made the account call {call:?}"),
        Ran::Proto(op) => panic!("{line} made the gate change {op:?}"),
        Ran::World(..) | Ran::Local(_) => panic!("{line} ran"),
    }
}

/// `line`'s canonical form with its target, or the first line of the reply refusing it.
#[cfg(any(feature = "feature-activity", feature = "feature-role-combat"))]
pub(crate) fn canonical(command: CommandDef<Handler>, line: &str) -> Result<String, String> {
    let trees = CommandTrees::new(vec![command]).expect("the command builds");
    let held = PermissionSet::all();

    let reply = match trees.run_line(line, &context(&held, TargetSource::None)) {
        LineOutcome::Run(run) => return Ok(run.parsed.canonical_line_with_target(run.command)),
        LineOutcome::Reply(reply) | LineOutcome::Invalid(reply) => reply,
        LineOutcome::Denied(denied) => denied.reply(),
        LineOutcome::SetTarget(_) => panic!("{line} named the target builtin"),
    };

    Err(render::plain(&reply).into_iter().next().unwrap_or_default())
}

/// Each line's canonical form, as a target game gets it, parses back to the same run and args.
pub(crate) fn assert_canonical_round_trips(commands: Vec<CommandDef<Handler>>, lines: &[&str]) {
    let trees = CommandTrees::new(commands).expect("the commands build");
    let held = PermissionSet::all();
    for line in lines {
        let LineOutcome::Run(first) = trees.run_line(line, &context(&held, TargetSource::None))
        else {
            panic!("{line} does not run");
        };

        let canonical = first.parsed.canonical_line(first.command);
        let target = first
            .parsed
            .target
            .map_or(TargetSource::None, TargetSource::Supplied);
        let again = first.command.parse(&canonical, &context(&held, target));
        let again = again.unwrap_or_else(|error| panic!("{canonical} from {line}: {error:?}"));

        assert_eq!(again.run, first.parsed.run, "{canonical}");
        assert_eq!(again.args, first.parsed.args, "{canonical}");
    }
}

/// The nodes `line` needs through `command` before its target is known.
pub(crate) fn line_required(command: CommandDef<Handler>, line: &str) -> Vec<String> {
    let trees = CommandTrees::new(vec![command]).expect("the command builds");
    let held = PermissionSet::all();
    let LineOutcome::Run(run) = trees.run_line(line, &context(&held, TargetSource::None)) else {
        panic!("{line} does not run");
    };

    let required = run.command.required(&run.parsed);

    required
        .iter()
        .map(|node| node.as_str().to_owned())
        .collect()
}

/// Each line's tree nodes are the ones its op needs, and the lines reach every op of `commands`.
///
/// The target game's recheck reads the op's, so a mismatch refuses or lets through a line.
pub(crate) fn assert_lines_need_their_ops_nodes(
    commands: Vec<CommandDef<Handler>>,
    lines: &[&str],
) {
    let trees = CommandTrees::new(commands).expect("the commands build");
    let held = PermissionSet::all();
    let mut reached = HashSet::new();
    for line in lines {
        let LineOutcome::Run(run) = trees.run_line(line, &context(&held, TargetSource::None))
        else {
            panic!("{line} does not run");
        };
        let Handler::Op(build) = *run.handler else {
            panic!("{line} builds no op");
        };

        let built = build(&run.parsed.args);
        let built = built.unwrap_or_else(|failure| panic!("{line}: {}", failure.text.to_plain()));
        let op = built.op.expect("a built op is set");
        let needed: Vec<&str> = op_node(&op).into_iter().chain(flag_node(&op)).collect();
        let required = run.command.required(&run.parsed);
        let required: Vec<&str> = required.iter().map(PermissionNode::as_str).collect();

        assert_eq!(required, needed, "{line}");
        reached.insert((run.command.name().to_owned(), run.parsed.run));
    }

    for tree in trees.commands() {
        let ops = tree.nodes().iter().filter_map(|node| node.run);
        for run in ops.filter(|run| matches!(tree.run(*run), Handler::Op(_))) {
            let name = tree.name().to_owned();
            assert!(
                reached.contains(&(name, run)),
                "no line reaches {run:?} of {}",
                tree.name()
            );
        }
    }
}

/// Each command's subcommand and extra nodes, each once, are the ones `SPLIT_COMMANDS` lists.
///
/// Missing there, a command's exact grants never gained `command.x.*` and reach no subcommand.
pub(crate) fn assert_split_as_listed(commands: Vec<CommandDef<Handler>>) {
    for command in commands {
        let trees = CommandTrees::new(vec![command]).expect("the command builds");
        let tree = &trees.commands()[0];
        let base = tree.permission().expect("a command has a node").as_str();
        // Its node runs nothing beside granted branches, so no stored grant needs a split.
        if !tree.names_own_node() {
            continue;
        }

        let below = |node: &open_shen_types::PermissionNode| {
            let rest = node.as_str().strip_prefix(base)?.strip_prefix('.')?;
            Some(rest.to_owned())
        };

        let nodes = tree.nodes().iter().skip(1);
        let mut subcommands: Vec<String> = nodes
            .clone()
            .filter_map(|node| node.permission.as_ref().and_then(below))
            .collect();
        let params = nodes.clone().flat_map(|node| &node.named);
        let extras = nodes
            .filter_map(|node| node.requires.as_ref())
            .chain(params.filter_map(|param| param.requires.as_ref()));
        let mut extra: Vec<String> = extras.filter_map(below).collect();
        subcommands.sort();
        subcommands.dedup();
        extra.sort();
        extra.dedup();

        let listed = SPLIT_COMMANDS.iter().find(|split| split.node == base);
        let (mut listed_subcommands, mut listed_extra) = match listed {
            Some(split) => (split.subcommands.to_vec(), split.extra.to_vec()),
            None => (Vec::new(), Vec::new()),
        };
        listed_subcommands.sort_unstable();
        listed_extra.sort_unstable();

        assert_eq!(subcommands, listed_subcommands, "the subcommands of {base}");
        assert_eq!(extra, listed_extra, "the extra nodes of {base}");
    }
}

/// The fixture pack plus Xingqiu, a copy of its traveller, so a born player has one to add.
pub(crate) fn avatar_pack() -> ResourcePack {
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

/// A player still on the born screen: no avatar yet.
pub(crate) fn unborn_world() -> (World, Entity) {
    let mut world = World::new();
    world.init_resource::<PlayerIndex>();
    world.insert_resource(GameData(Arc::new(avatar_pack())));
    world.insert_resource(BagLimits::default());
    world.insert_resource(WallClock::new(UnixMillis(1_795_003_200_000)));
    world.init_resource::<Outbox>();
    world.init_resource::<SignalQueue>();
    let player = spawn_player(&mut world, ME).unwrap();

    (world, player)
}

/// A born player who owns the traveller.
pub(crate) fn avatar_world() -> (World, Entity) {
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
