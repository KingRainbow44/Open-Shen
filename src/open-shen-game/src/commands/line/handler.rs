//! The game's handler on the command tree, and what a parsed line makes.

use open_shen_command_dispatch::{AccountCall, Call, Prepared};
use open_shen_commands::{Args, Failure, RAW_WORDS, Reply};
use open_shen_ecs::prelude::WorldExec;
use open_shen_transport::admin::{AdminOp, CustomOp, ProtoOp, admin_op};

use crate::runtime::RuntimeEnv;

pub type CommandTrees = open_shen_commands::CommandRegistry<Handler>;

/// Builds the op of a typed command, which the router sends wherever its owner is.
pub type OpBuilder = fn(&Args) -> Result<AdminOp, Failure>;

/// Builds the account call of a typed command, made with the caller's own set as `held`.
pub type AccountBuilder = fn(&Args) -> Result<AccountCall, Failure>;

/// Builds the protocol change of a typed command, which the router sends to every gate.
pub type ProtoBuilder = fn(&Args) -> Result<ProtoOp, Failure>;

/// Runs a typed command on this process with no target, off the async threads.
pub type LocalBuilder = fn(&RuntimeEnv, Args) -> Result<Reply, Failure>;

/// What a line on the game's command tree runs.
#[derive(Clone, Copy, Debug)]
pub enum Handler {
    /// Another game's command: typed and canonical words with its game's hash, else plain words.
    Remote(Option<u64>),
    Op(OpBuilder),
    Account(AccountBuilder),
    Proto(ProtoBuilder),
    Local(LocalBuilder),
    /// A plugin's command: its typed and canonical words travel as a `CustomOp` to the target.
    World(WorldExec),
    /// A server plugin's command: routed like `World` when targeted, else run on its service.
    #[cfg(feature = "plugins")]
    Plugin(crate::plugin::PluginCommand),
}

/// A local command with what it runs on, run on this process by the console.
pub struct LocalRun {
    exec: LocalExec,
    args: Args,
}

#[derive(Clone, Copy)]
enum LocalExec {
    Builder(LocalBuilder),
    #[cfg(feature = "plugins")]
    Plugin(crate::plugin::PluginCommand),
}

impl LocalRun {
    /// The reply, or the failure's text.
    pub fn run(self, env: &RuntimeEnv) -> Result<Reply, String> {
        match self.exec {
            LocalExec::Builder(exec) => {
                exec(env, self.args).map_err(|failure| failure.text.to_plain())
            }
            #[cfg(feature = "plugins")]
            LocalExec::Plugin(command) => {
                crate::plugin::run_service_command(env, command, &self.args)
            }
        }
    }
}

/// What a parsed line makes: an op to route, a local run, an account call or a gate change.
pub fn prepare(call: &Call<'_, Handler>, tree_hash: u64) -> Result<Prepared<LocalRun>, Reply> {
    match *call.handler {
        Handler::Op(build) => build(call.args)
            .map(Prepared::Route)
            .map_err(|failure| failure.reply()),
        Handler::Account(build) => build(call.args)
            .map(Prepared::Account)
            .map_err(|failure| failure.reply()),
        Handler::Proto(build) => build(call.args)
            .map(Prepared::Proto)
            .map_err(|failure| failure.reply()),
        Handler::Local(exec) => Ok(Prepared::Local(LocalRun {
            exec: LocalExec::Builder(exec),
            args: call.args.clone(),
        })),
        Handler::World(_) => Ok(Prepared::Route(typed(call, tree_hash))),
        #[cfg(feature = "plugins")]
        Handler::Plugin(command) if command.targeted => Ok(Prepared::Route(typed(call, tree_hash))),
        #[cfg(feature = "plugins")]
        Handler::Plugin(command) => Ok(Prepared::Local(LocalRun {
            exec: LocalExec::Plugin(command),
            args: call.args.clone(),
        })),
        Handler::Remote(Some(sent)) => Ok(Prepared::Route(typed(call, sent))),
        Handler::Remote(None) => {
            let op = custom(call.command, raw_words(call), Vec::new(), 0);
            Ok(Prepared::Route(op))
        }
    }
}

fn raw_words(call: &Call<'_, Handler>) -> Vec<String> {
    let words = call.args.strs(RAW_WORDS).unwrap_or_default();

    words.into_iter().map(str::to_owned).collect()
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
    use open_shen_commands::{ArgValue, Args};

    use super::*;
    use crate::commands::{self, CommandRegistry};

    fn stock() -> CommandRegistry {
        CommandRegistry::new(commands::stock_commands()).unwrap()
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

        prepare(&call, 0)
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

        let admin_op::Op::Custom(custom) = routed(prepare(&call, 7)) else {
            panic!("not a custom op");
        };
        assert_eq!(custom.name, "snow");
        assert_eq!(custom.args, ["d=30", "\"deep snow\""]);
        assert_eq!(custom.canonical, ["30", "\"deep snow\""]);
        assert_eq!(custom.tree_hash, 7);
    }

    #[test]
    fn a_typed_local_command_takes_its_args_to_run_here() {
        let args: Args = [("main", ArgValue::Id(351))].into_iter().collect();

        let prepared = prepared_with("quest-report", &args, &[]);

        let Ok(Prepared::Local(LocalRun { args, .. })) = prepared else {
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

        let admin_op::Op::Custom(custom) = routed(prepare(&call, 7)) else {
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

        let op = routed(prepare(&call, 0));

        let admin_op::Op::Custom(custom) = op else {
            panic!("not a custom op");
        };
        assert_eq!(
            (custom.name.as_str(), custom.args),
            ("snow", vec!["30".to_owned()])
        );
    }
}
