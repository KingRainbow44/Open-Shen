//! The game's handler on the command tree: typed commands, and every spec as a legacy command.

use open_shen_command_dispatch::{AccountCall, Call, Prepared};
use open_shen_commands::{
    Args, CommandDef, Failure, RAW_WORDS, RegistryError, Reply, legacy, render,
};
use open_shen_ecs::prelude::WorldExec;
use open_shen_transport::admin::{AdminOp, CustomOp, admin_op};

use super::args::{ArgError, ArgReader};
use super::{CommandSpec, LocalExec, SpecKind, TargetRule};
use crate::runtime::RuntimeEnv;

pub type CommandTrees = open_shen_commands::CommandRegistry<Handler>;

/// Builds the op of a typed command, which the router sends wherever its owner is.
pub type OpBuilder = fn(&Args) -> Result<AdminOp, Failure>;

/// Builds the account call of a typed command, made with the caller's own set as `held`.
pub type AccountBuilder = fn(&Args) -> Result<AccountCall, Failure>;

/// Runs a typed command on this process with no target, off the async threads.
pub type LocalBuilder = fn(&RuntimeEnv, Args) -> Result<Reply, Failure>;

/// What a line on the game's command tree runs.
#[derive(Clone, Copy, Debug)]
pub enum Handler {
    /// A spec by its index in `CommandRegistry::specs`; its parser reads the line's raw words.
    Legacy(usize),
    /// Another game's command: typed and canonical words with its game's hash, else plain words.
    Remote(Option<u64>),
    Op(OpBuilder),
    Account(AccountBuilder),
    Local(LocalBuilder),
    /// A plugin's command: its typed and canonical words travel as a `CustomOp` to the target.
    World(WorldExec),
}

/// A local command with what it runs on, run on this process by the console.
pub enum LocalRun {
    Legacy { exec: LocalExec, words: Vec<String> },
    Typed { exec: LocalBuilder, args: Args },
}

impl LocalRun {
    /// The reply's plain lines, or the failure's text.
    pub fn run(self, env: &RuntimeEnv) -> Result<Vec<String>, String> {
        match self {
            Self::Legacy { exec, words } => exec(env, &words),
            Self::Typed { exec, args } => exec(env, args)
                .map(|reply| render::plain(&reply))
                .map_err(|failure| failure.text.to_plain()),
        }
    }
}

/// The specs as legacy trees beside the typed commands, builtins left to the tree.
pub(super) fn trees(
    specs: &[CommandSpec],
    commands: Vec<CommandDef<Handler>>,
) -> Result<CommandTrees, RegistryError> {
    let specs = specs.iter().enumerate();
    let legacy = specs.filter_map(|(index, spec)| legacy_def(index, spec));

    CommandTrees::new(legacy.chain(commands).collect())
}

fn legacy_def(index: usize, spec: &CommandSpec) -> Option<CommandDef<Handler>> {
    if matches!(spec.kind, SpecKind::Builtin(_)) {
        return None;
    }

    let node = spec.node.unwrap_or_default();
    let summary = format!("{}: {}", spec.usage, spec.summary);
    let mut def = legacy(
        spec.name,
        node,
        tree_rule(spec.target),
        Handler::Legacy(index),
    );
    for alias in spec.aliases {
        def = def.alias(alias);
    }

    Some(def.summary(&summary))
}

/// What a parsed line makes: an op to route, a local run or an account call.
pub fn prepare(
    specs: &[CommandSpec],
    call: &Call<'_, Handler>,
    tree_hash: u64,
) -> Result<Prepared<LocalRun>, Reply> {
    match *call.handler {
        Handler::Op(build) => build(call.args)
            .map(Prepared::Route)
            .map_err(|failure| failure.reply()),
        Handler::Account(build) => build(call.args)
            .map(Prepared::Account)
            .map_err(|failure| failure.reply()),
        Handler::Local(exec) => Ok(Prepared::Local(LocalRun::Typed {
            exec,
            args: call.args.clone(),
        })),
        Handler::World(_) => Ok(Prepared::Route(typed(call, tree_hash))),
        Handler::Remote(Some(sent)) => Ok(Prepared::Route(typed(call, sent))),
        Handler::Remote(None) => {
            let op = custom(call.command, raw_words(call), Vec::new(), 0);
            Ok(Prepared::Route(op))
        }
        Handler::Legacy(index) => prepare_legacy(&specs[index], raw_words(call)),
    }
}

fn raw_words(call: &Call<'_, Handler>) -> Vec<String> {
    let words = call.args.strs(RAW_WORDS).unwrap_or_default();

    words.into_iter().map(str::to_owned).collect()
}

/// Routes a custom spec's words as typed, or checks a local spec's before it runs.
fn prepare_legacy(spec: &CommandSpec, words: Vec<String>) -> Result<Prepared<LocalRun>, Reply> {
    match spec.kind {
        SpecKind::Custom(_) => Ok(Prepared::Route(custom(spec.name, words, Vec::new(), 0))),
        SpecKind::Local { check, exec } => {
            let mut reader = ArgReader::new(&words);
            check(&mut reader)
                .and_then(|()| reader.finish())
                .map_err(|error: ArgError| {
                    Reply::error(format!("{error}.")).line(format!("Usage: {}", spec.usage))
                })?;

            Ok(Prepared::Local(LocalRun::Legacy { exec, words }))
        }
        SpecKind::Builtin(_) => unreachable!("builtins are never registered as legacy trees"),
    }
}

fn tree_rule(rule: TargetRule) -> open_shen_commands::TargetRule {
    match rule {
        TargetRule::None => open_shen_commands::TargetRule::None,
        TargetRule::Player => open_shen_commands::TargetRule::Player,
        TargetRule::Online => open_shen_commands::TargetRule::Online,
    }
}

/// By canonical name: the target game matches names only.
fn custom(name: &str, args: Vec<String>, canonical: Vec<String>, tree_hash: u64) -> AdminOp {
    let op = CustomOp {
        name: name.to_owned(),
        args,
        tree_hash,
        canonical,
        ..CustomOp::default()
    };

    AdminOp {
        op: Some(admin_op::Op::Custom(op)),
        ..AdminOp::default()
    }
}

/// The words as typed, which an older target reads, and the canonical ones beside the hash.
fn typed(call: &Call<'_, Handler>, tree_hash: u64) -> AdminOp {
    let (raw, canonical) = (call.raw.to_vec(), call.canonical.to_vec());

    custom(call.command, raw, canonical, tree_hash)
}

#[cfg(test)]
mod tests {
    use open_shen_commands::{ArgValue, Args, reader};

    use open_shen_ecs::prelude::{Entity, World};

    use super::*;
    use crate::commands::args::ArgReader;
    use crate::commands::{self, CommandRegistry};

    fn stock() -> CommandRegistry {
        CommandRegistry::new(commands::stock(), commands::stock_commands()).unwrap()
    }

    fn rain(_: &mut World, _: Entity, _: &[String]) -> Result<Vec<String>, String> {
        Ok(vec!["It rains.".to_owned()])
    }

    fn check_live(reader: &mut ArgReader<'_>) -> Result<(), ArgError> {
        reader
            .flag("live")
            .then_some(())
            .ok_or(ArgError::Missing("--live"))
    }

    fn report(_: &RuntimeEnv, _: &[String]) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    /// A custom `rain` and a local `report`, the shapes no stock spec keeps.
    fn legacy_specs() -> Vec<CommandSpec> {
        let spec = |name, kind| CommandSpec {
            name,
            aliases: &[],
            usage: name,
            summary: "",
            node: Some("command.rain"),
            target: TargetRule::Online,
            kind,
        };

        vec![
            spec("rain", SpecKind::Custom(rain)),
            CommandSpec {
                usage: "report --live",
                node: Some("command.report"),
                target: TargetRule::None,
                ..spec(
                    "report",
                    SpecKind::Local { check: check_live, exec: report },
                )
            },
        ]
    }

    /// What the first handler of `name` makes of `args` and `canonical`.
    fn prepared_with(
        name: &str,
        args: &Args,
        canonical: &[String],
    ) -> Result<Prepared<LocalRun>, Reply> {
        let registry = stock();
        let tree = registry
            .trees()
            .commands()
            .iter()
            .find(|tree| tree.name() == name);
        let tree = tree.expect("a stock command");
        let run = tree.nodes().iter().find_map(|node| node.run).unwrap();
        let call = Call {
            command: name,
            handler: tree.run(run),
            args,
            canonical,
            raw: &[],
            target: None,
            language: None,
        };

        prepare(registry.specs(), &call, 0)
    }

    /// What the legacy test spec `name` makes of `line`'s words.
    fn prepared(name: &str, line: &str) -> Result<Prepared<LocalRun>, Reply> {
        let words = reader::read(line).unwrap().into_iter();
        let words = words.map(|word| ArgValue::Word(word.text.into())).collect();
        let args: Args = [(RAW_WORDS, ArgValue::List(words))].into_iter().collect();
        let specs = legacy_specs();
        let index = specs.iter().position(|spec| spec.name == name).unwrap();
        let call = Call {
            command: name,
            handler: &Handler::Legacy(index),
            args: &args,
            canonical: &[],
            raw: &[],
            target: None,
            language: None,
        };

        prepare(&specs, &call, 0)
    }

    fn routed(prepared: Result<Prepared<LocalRun>, Reply>) -> admin_op::Op {
        match prepared {
            Ok(Prepared::Route(op)) => op.op.unwrap(),
            _ => panic!("expected an op to route"),
        }
    }

    fn plain(prepared: Result<Prepared<LocalRun>, Reply>) -> Vec<String> {
        match prepared {
            Err(reply) => open_shen_commands::render::plain(&reply),
            Ok(_) => panic!("expected an error"),
        }
    }

    #[test]
    fn every_spec_but_the_builtins_registers_beside_the_typed_commands() {
        let registry = stock();

        let builtins = registry
            .specs()
            .iter()
            .filter(|spec| matches!(spec.kind, SpecKind::Builtin(_)))
            .count();
        let legacy = registry.specs().len() - builtins;
        let typed = commands::stock_commands().len();
        assert_eq!(registry.trees().commands().len(), legacy + typed);
        assert_eq!(registry.typed().count(), typed);
        assert!(registry.trees().find("g").is_some());
    }

    #[test]
    fn a_typed_op_command_builds_its_op_from_the_args() {
        let args: Args = [("item", ArgValue::Id(202)), ("count", ArgValue::Int(5))]
            .into_iter()
            .collect();

        let admin_op::Op::GrantItems(grant) = routed(prepared_with("give", &args, &[])) else {
            panic!("not a grant");
        };
        assert_eq!((grant.items[0].item, grant.items[0].count), (202, 5));
    }

    #[test]
    fn a_builders_failure_is_the_reply() {
        let args: Args = [("item", ArgValue::Word("mora".into()))]
            .into_iter()
            .collect();

        let reply = plain(prepared_with("give", &args, &[]));

        assert!(reply[0].starts_with("Error: The command read the argument item"));
    }

    #[test]
    fn a_world_command_routes_its_raw_and_canonical_words_with_its_tree_hash() {
        let call = Call {
            command: "snow",
            handler: &Handler::World(|_, _, _| Ok(Reply::success("It snows."))),
            args: &Args::default(),
            canonical: &["30".to_owned(), "\"deep snow\"".to_owned()],
            raw: &["d=30".to_owned(), "\"deep snow\"".to_owned()],
            target: None,
            language: None,
        };

        let admin_op::Op::Custom(custom) = routed(prepare(&[], &call, 7)) else {
            panic!("not a custom op");
        };
        assert_eq!(custom.name, "snow");
        assert_eq!(custom.args, ["d=30", "\"deep snow\""]);
        assert_eq!(custom.canonical, ["30", "\"deep snow\""]);
        assert_eq!(custom.tree_hash, 7);
    }

    #[test]
    fn a_custom_spec_routes_its_words_by_its_canonical_name() {
        let op = routed(prepared("rain", "30"));

        let admin_op::Op::Custom(custom) = op else {
            panic!("not a custom op");
        };
        assert_eq!(
            (custom.name.as_str(), custom.args),
            ("rain", vec!["30".to_owned()])
        );
        assert_eq!(custom.tree_hash, 0);
    }

    #[test]
    fn a_local_spec_checks_its_words_before_it_runs() {
        assert!(matches!(
            prepared("report", "--live"),
            Ok(Prepared::Local(LocalRun::Legacy { .. }))
        ));
        assert_eq!(
            plain(prepared("report", "--live --verbose"))[0],
            "Error: unexpected --verbose."
        );
    }

    #[test]
    fn a_typed_local_command_takes_its_args_to_run_here() {
        let args: Args = [("main", ArgValue::Id(351))].into_iter().collect();

        let prepared = prepared_with("quest-report", &args, &[]);

        let Ok(Prepared::Local(LocalRun::Typed { args, .. })) = prepared else {
            panic!("not a typed local run");
        };
        assert_eq!(args.id("main"), Ok(351));
    }

    #[test]
    fn another_games_typed_command_routes_its_words_with_the_hash_it_came_with() {
        let call = Call {
            command: "snow",
            handler: &Handler::Remote(Some(42)),
            args: &Args::default(),
            canonical: &["202".to_owned()],
            raw: &["Mora".to_owned()],
            target: None,
            language: None,
        };

        let admin_op::Op::Custom(custom) = routed(prepare(&[], &call, 7)) else {
            panic!("not a custom op");
        };
        assert_eq!(custom.name, "snow");
        assert_eq!(custom.args, ["Mora"]);
        assert_eq!(custom.canonical, ["202"]);
        assert_eq!(custom.tree_hash, 42);
    }

    #[test]
    fn another_games_command_without_a_tree_routes_its_raw_words_by_name() {
        let args: Args = [(RAW_WORDS, ArgValue::List(vec![ArgValue::Word("30".into())]))]
            .into_iter()
            .collect();
        let call = Call {
            command: "snow",
            handler: &Handler::Remote(None),
            args: &args,
            canonical: &[],
            raw: &["30".to_owned()],
            target: None,
            language: None,
        };

        let op = routed(prepare(&[], &call, 0));

        let admin_op::Op::Custom(custom) = op else {
            panic!("not a custom op");
        };
        assert_eq!(
            (custom.name.as_str(), custom.args),
            ("snow", vec!["30".to_owned()])
        );
    }
}
