//! Fixtures the command tests share: a stub lookup, two players and line runners.

use open_shen_command_dispatch::AccountCall;
use open_shen_commands::{
    Args, Caller, Candidate, CommandDef, Context, HelpLayout, LineOutcome, Lookup, LookupCx,
    LookupKey, OnlinePlayer, Players, Resolved, TargetSource, render,
};
use open_shen_ecs::prelude::{Entity, World};
use open_shen_transport::admin::admin_op;
use open_shen_types::{PermissionSet, SPLIT_COMMANDS, Uid};

use super::handler::{CommandTrees, Handler};

pub(crate) const ME: Uid = Uid(100_000_001);
pub(crate) const LUMINE: Uid = Uid(100_000_002);
pub(crate) const MORA: u32 = 202;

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
        other => panic!("{line} runs {other:?}, which builds nothing here"),
    };

    built.unwrap_or_else(|failure| Ran::Refused(render::plain(&failure.reply())))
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

/// The op `line` builds.
///
/// Panics with the reply when it builds none.
pub(crate) fn op(command: CommandDef<Handler>, line: &str) -> admin_op::Op {
    match run(command, line) {
        Ran::Op(op) => op,
        Ran::Account(call) => panic!("{line} made the account call {call:?}"),
        Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
    }
}

/// The reply's first line when `line` builds nothing.
pub(crate) fn refused(command: CommandDef<Handler>, line: &str) -> String {
    match run(command, line) {
        Ran::Refused(lines) => lines.into_iter().next().unwrap_or_default(),
        Ran::Op(op) => panic!("{line} built {op:?}"),
        Ran::Account(call) => panic!("{line} made the account call {call:?}"),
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

/// In `SPLIT_COMMANDS` ahead of the quest book's grammar, which brings them to `quest`.
const QUEST_BOOK_SUBCOMMANDS: [&str; 4] = ["fail", "global", "rollback", "var"];

/// Each command's subcommand and extra nodes are the ones `SPLIT_COMMANDS` lists for it.
///
/// Missing there, a command's exact grants never gained `command.x.*` and reach no subcommand.
pub(crate) fn assert_split_as_listed(commands: Vec<CommandDef<Handler>>) {
    for command in commands {
        let trees = CommandTrees::new(vec![command]).expect("the command builds");
        let tree = &trees.commands()[0];
        let base = tree.permission().expect("a command has a node").as_str();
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
        extra.sort();
        extra.dedup();

        let listed = SPLIT_COMMANDS.iter().find(|split| split.node == base);
        let (mut listed_subcommands, mut listed_extra) = match listed {
            Some(split) => (split.subcommands.to_vec(), split.extra.to_vec()),
            None => (Vec::new(), Vec::new()),
        };
        if base == "command.quest" {
            listed_subcommands.retain(|sub| !QUEST_BOOK_SUBCOMMANDS.contains(sub));
        }
        listed_subcommands.sort_unstable();
        listed_extra.sort_unstable();

        assert_eq!(subcommands, listed_subcommands, "the subcommands of {base}");
        assert_eq!(extra, listed_extra, "the extra nodes of {base}");
    }
}
