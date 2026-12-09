//! The game's handler on the command tree: every spec as a legacy command, read by its old parser.

use open_shen_command_dispatch::{Call, Prepared};
use open_shen_commands::{CommandDef, RAW_WORDS, RegistryError, Reply, legacy};
use open_shen_transport::admin::{AdminOp, CustomOp, admin_op};

use super::args::{ArgError, ArgReader, Names};
use super::{CommandRegistry, CommandSpec, LocalExec, SpecKind, TargetRule};

pub type CommandTrees = open_shen_commands::CommandRegistry<Handler>;

/// What a line on the game's command tree runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// A spec by its index in `CommandRegistry::specs`; its parser reads the line's raw words.
    Legacy(usize),
    /// Another game's command, routed by name with its raw words.
    Remote,
}

/// A local spec with its words, run on this process by the console.
pub struct LocalRun {
    pub exec: LocalExec,
    pub words: Vec<String>,
}

/// Every spec but the builtins, which the tree answers itself.
pub fn legacy_trees(registry: &CommandRegistry) -> Result<CommandTrees, RegistryError> {
    let specs = registry.specs().iter().enumerate();
    let defs = specs.filter_map(|(index, spec)| legacy_def(index, spec));

    CommandTrees::new(defs.collect())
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

/// What the old parser makes of a legacy line's words: an op to route, a local run, a call.
pub fn prepare(
    registry: &CommandRegistry,
    call: &Call<'_, Handler>,
    names: &Names<'_>,
) -> Result<Prepared<LocalRun>, Reply> {
    let words: Vec<String> = call
        .args
        .strs(RAW_WORDS)
        .unwrap_or_default()
        .into_iter()
        .map(str::to_owned)
        .collect();

    let Handler::Legacy(index) = *call.handler else {
        return Ok(Prepared::Route(custom(call.command, words)));
    };

    let spec = &registry.specs()[index];
    let invalid =
        |error: ArgError| Reply::error(format!("{error}.")).line(format!("Usage: {}", spec.usage));

    match spec.kind {
        SpecKind::Op(parser) => {
            let op = read_all(&words, |reader| parser(reader, names)).map_err(invalid)?;
            Ok(Prepared::Route(op))
        }
        SpecKind::Custom(_) => Ok(Prepared::Route(custom(spec.name, words))),
        SpecKind::Local { check, exec } => {
            read_all(&words, check).map_err(invalid)?;
            Ok(Prepared::Local(LocalRun { exec, words }))
        }
        SpecKind::Account(parser) => {
            let account = read_all(&words, parser).map_err(invalid)?;
            Ok(Prepared::Account(account))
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

fn read_all<T>(
    words: &[String],
    read: impl FnOnce(&mut ArgReader<'_>) -> Result<T, ArgError>,
) -> Result<T, ArgError> {
    let mut reader = ArgReader::new(words);
    let value = read(&mut reader)?;
    reader.finish()?;

    Ok(value)
}

/// By canonical name: the target game matches names only.
fn custom(name: &str, args: Vec<String>) -> AdminOp {
    let op = CustomOp { name: name.to_owned(), args, ..CustomOp::default() };

    AdminOp {
        op: Some(admin_op::Op::Custom(op)),
        ..AdminOp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_command_dispatch::AccountCall;
    use open_shen_commands::{ArgValue, Args, reader};
    use open_shen_resources::{Lang, NameIndex, NameKind, NameRow, QuestTables};
    use open_shen_transport::proto::SetPermissionsReq;

    use super::*;
    use crate::commands;

    fn index() -> NameIndex {
        let rows = vec![NameRow {
            kind: NameKind::Item,
            id: 104013,
            name: "Mystic Enhancement Ore".to_owned(),
            alias: false,
        }];
        NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)]))
    }

    fn stock() -> CommandRegistry {
        CommandRegistry::new(commands::stock()).unwrap()
    }

    /// The handler `name` registers as, given `line`'s words.
    fn prepared(name: &str, line: &str) -> Result<Prepared<LocalRun>, Reply> {
        let registry = stock();
        let trees = legacy_trees(&registry).unwrap();
        let tree = trees.commands().iter().find(|tree| tree.name() == name);
        let handler = tree.unwrap().run(open_shen_commands::RunId(0));
        let words = reader::read(line).unwrap().into_iter();
        let words = words.map(|word| ArgValue::Word(word.text.into())).collect();
        let args: Args = [(RAW_WORDS, ArgValue::List(words))].into_iter().collect();
        let call = Call {
            command: name,
            handler,
            args: &args,
            target: None,
            language: None,
        };
        let (index, quests) = (index(), QuestTables::default());
        let names = Names { index: &index, lang: Lang::En, quests: &quests };

        prepare(&registry, &call, &names)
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
    fn every_stock_spec_but_the_builtins_registers_as_a_legacy_tree() {
        let registry = stock();

        let trees = legacy_trees(&registry).unwrap();

        let builtins = registry
            .specs()
            .iter()
            .filter(|spec| matches!(spec.kind, SpecKind::Builtin(_)))
            .count();
        assert_eq!(trees.commands().len(), registry.specs().len() - builtins);
        assert!(trees.find("g").is_some());
    }

    #[test]
    fn an_op_spec_parses_its_words_with_pack_names() {
        let op = routed(prepared("give", r#""mystic enhancement ore" 5"#));

        let admin_op::Op::GrantItems(grant) = op else {
            panic!("not a grant");
        };
        assert_eq!((grant.items[0].item, grant.items[0].count), (104013, 5));
    }

    #[test]
    fn a_parse_error_answers_with_the_specs_usage() {
        assert_eq!(
            plain(prepared("give", "202 ten")),
            [
                "Error: count must be a number, got ten.",
                "Usage: give <item_id> [count]"
            ]
        );
    }

    #[test]
    fn a_custom_spec_routes_its_words_by_its_canonical_name() {
        let op = routed(prepared("relog", ""));

        let admin_op::Op::Custom(custom) = op else {
            panic!("not a custom op");
        };
        assert_eq!((custom.name.as_str(), custom.args.len()), ("relog", 0));
    }

    #[test]
    fn a_local_spec_checks_its_words_before_it_runs() {
        assert!(matches!(
            prepared("quest-report", "--live --json"),
            Ok(Prepared::Local(_))
        ));
        assert_eq!(
            plain(prepared("quest-report", "--live --verbose"))[0],
            "Error: unexpected --verbose."
        );
    }

    #[test]
    fn an_account_spec_parses_its_call() {
        let set = SetPermissionsReq {
            account_id: 7,
            permissions: "command.give".to_owned(),
            ..SetPermissionsReq::default()
        };

        let Ok(Prepared::Account(call)) = prepared("permission", "set 7 command.give") else {
            panic!("expected an account call");
        };
        assert_eq!(call, AccountCall::Set(set));
    }

    #[test]
    fn another_games_command_routes_its_words_by_name() {
        let args: Args = [(RAW_WORDS, ArgValue::List(vec![ArgValue::Word("30".into())]))]
            .into_iter()
            .collect();
        let call = Call {
            command: "snow",
            handler: &Handler::Remote,
            args: &args,
            target: None,
            language: None,
        };
        let (index, quests) = (index(), QuestTables::default());
        let names = Names { index: &index, lang: Lang::En, quests: &quests };

        let op = routed(prepare(&stock(), &call, &names));

        let admin_op::Op::Custom(custom) = op else {
            panic!("not a custom op");
        };
        assert_eq!(
            (custom.name.as_str(), custom.args),
            ("snow", vec!["30".to_owned()])
        );
    }
}
