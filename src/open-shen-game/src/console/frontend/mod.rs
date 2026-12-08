//! `run_line`: the path from a typed line to an admin request, shared by every frontend.

#[cfg(feature = "feature-social")]
pub(crate) mod chat;
pub(crate) mod gm_talk;
pub(crate) mod serve;
pub mod stdin;

use open_shen_transport::admin::{
    AdminError, AdminOp, AdminOutcome, AdminRequest, Caller, CustomOp, admin_op, flag_node,
};
use open_shen_transport::proto::CommandInfo;
use open_shen_types::{PermissionNode, PermissionSet, Uid};

use super::args::{ArgError, ArgReader, Names, tokenize};
use super::remote::RemoteCommands;
use super::{
    AccountCall, Builtin, CommandRegistry, CommandSpec, LocalExec, OpParser, SpecKind, TargetRule,
    registry,
};

pub struct LineInput<'a> {
    pub caller: Caller,
    /// The stdin operator passes `PermissionSet::all()`.
    pub permissions: &'a PermissionSet,
    pub remembered: Option<Uid>,
    pub names: Names<'a>,
    /// Custom commands other game servers registered.
    pub remote: &'a RemoteCommands,
    pub line: &'a str,
}

// Only tests compare results, and never a `Local` by its function.
#[allow(unpredictable_function_pointer_comparisons)]
#[derive(Debug, PartialEq)]
pub enum LineResult {
    /// Needs the router, which the frontend awaits.
    Route(AdminRequest),
    /// Answered here: help text.
    Reply(Vec<String>),
    /// A line that does not parse, with the command's usage when the command is known.
    Invalid {
        error: String,
        usage: Option<&'static str>,
    },
    SetTarget(Option<Uid>),
    /// Refused before anything was sent, and the frontend writes the audit row and replies.
    Denied {
        command: String,
        target: Option<Uid>,
        node: PermissionNode,
    },
    /// Neither this game nor the region's table knows the name.
    Unknown(String),
    /// Runs on this process, and the frontend writes its audit row.
    Local {
        command: &'static str,
        exec: LocalExec,
        args: Vec<String>,
    },
    /// The frontend awaits the router with the caller's own set as `held`.
    Account(AccountCall),
}

/// Pure: tokenize, find the spec (here, then remote), resolve the target, check, parse.
pub fn run_line(registry: &CommandRegistry, input: LineInput<'_>) -> LineResult {
    let words = match tokenize(input.line) {
        Ok(words) => words,
        Err(error) => return invalid(error, None),
    };

    let Some(mut line) = split(words) else {
        return LineResult::Reply(vec!["type help for the commands".to_owned()]);
    };

    let Some(found) = lookup_command(registry, input.remote, &line.name) else {
        return LineResult::Unknown(line.name);
    };

    if let Found::Local(spec) = found
        && let SpecKind::Builtin(builtin) = spec.kind
    {
        return match builtin {
            Builtin::Help => help(registry, &input, &line.args),
            Builtin::Target => target(spec, &line.args),
        };
    }

    let usage = found.usage();
    let Some(target) = resolve_target(found.rule(), &mut line.args, &input) else {
        return invalid(ArgError::Missing("@uid"), usage);
    };

    let (command, node) = found.guard();
    let Some(node) = command_node(node) else {
        let error = format!("command {command} has the bad permission node {node}");
        return LineResult::Invalid { error, usage };
    };

    let refused = required(&node, &input.caller, target)
        .into_iter()
        .find(|node| !input.permissions.allows(node));
    if let Some(node) = refused {
        return LineResult::Denied { command: command.to_owned(), target, node };
    }

    let op = match parse_op(found, line.args, &input.names, usage) {
        Ok(op) => op,
        Err(result) => return *result,
    };

    if let Some(node) = refused_flag(&op, input.permissions) {
        return LineResult::Denied { command: command.to_owned(), target, node };
    }

    LineResult::Route(AdminRequest {
        caller: input.caller,
        region: None,
        target,
        server: None,
        op,
    })
}

/// The local or remote command `name` names, if any.
fn lookup_command<'a>(
    registry: &'a CommandRegistry,
    remote: &'a RemoteCommands,
    name: &str,
) -> Option<Found<'a>> {
    match registry.get(name) {
        Some(spec) => Some(Found::Local(spec)),
        None => remote
            .get(name)
            .map(|(info, target, _)| Found::Remote(info, target)),
    }
}

/// The op to route, or the result that ends the line: a local command or an account call.
fn parse_op(
    found: Found<'_>,
    args: Vec<String>,
    names: &Names<'_>,
    usage: Option<&'static str>,
) -> Result<AdminOp, Box<LineResult>> {
    match found {
        Found::Local(CommandSpec { kind: SpecKind::Op(parser), .. }) => {
            parse(*parser, &args, names).map_err(|error| Box::new(invalid(error, usage)))
        }
        Found::Local(CommandSpec { name, kind: SpecKind::Local { check, exec }, .. }) => {
            Err(Box::new(match read_all(&args, *check) {
                Ok(()) => LineResult::Local { command: name, exec: *exec, args },
                Err(error) => invalid(error, usage),
            }))
        }
        Found::Local(CommandSpec { kind: SpecKind::Account(parser), .. }) => {
            Err(Box::new(match read_all(&args, *parser) {
                Ok(call) => LineResult::Account(call),
                Err(error) => invalid(error, usage),
            }))
        }
        _ => Ok(custom(found.guard().0, args)),
    }
}

/// What the caller must hold for a command guarded by `node` aimed at `target`.
pub fn required(
    node: &PermissionNode,
    caller: &Caller,
    target: Option<Uid>,
) -> Vec<PermissionNode> {
    let own = matches!(caller, Caller::Player(uid) if Some(*uid) == target);
    if target.is_none() || own {
        return vec![node.clone()];
    }

    let others = format!("{}.others", node.as_str());
    let others = PermissionNode::parse(&others).expect("command nodes leave room for .others");

    vec![node.clone(), others]
}

/// Lines a finished request prints, an error being one line, "error: ...".
pub fn render(result: Result<AdminOutcome, AdminError>) -> Vec<String> {
    match result {
        Ok(outcome) if outcome.lines.is_empty() => vec!["ok".to_owned()],
        Ok(outcome) => outcome.lines,
        Err(error) => vec![format!("error: {error}")],
    }
}

struct Line {
    name: String,
    args: Vec<String>,
}

#[derive(Clone, Copy)]
enum Found<'a> {
    Local(&'a CommandSpec),
    Remote(&'a CommandInfo, TargetRule),
}

impl<'a> Found<'a> {
    fn rule(self) -> TargetRule {
        match self {
            Self::Local(spec) => spec.target,
            Self::Remote(_, rule) => rule,
        }
    }

    /// Another game's usage is shown by `help`, not under a parse error.
    fn usage(self) -> Option<&'static str> {
        match self {
            Self::Local(spec) => Some(spec.usage),
            Self::Remote(..) => None,
        }
    }

    /// The canonical name and its node.
    ///
    /// Only a builtin has none, and builtins never get here.
    fn guard(self) -> (&'a str, &'a str) {
        match self {
            Self::Local(spec) => (spec.name, spec.node.unwrap_or_default()),
            Self::Remote(info, _) => (info.name.as_str(), info.node.as_str()),
        }
    }
}

/// Takes a targeted command's `@uid` out of `args`.
///
/// `None` if there is no `@uid`, remembered target or own uid.
fn resolve_target(
    rule: TargetRule,
    args: &mut Vec<String>,
    input: &LineInput<'_>,
) -> Option<Option<Uid>> {
    if rule == TargetRule::None {
        return Some(None);
    }

    let at = args.iter().position(|word| at_uid(word).is_some());
    let at = at.and_then(|index| at_uid(&args.remove(index)));
    let own = match &input.caller {
        Caller::Player(uid) => Some(*uid),
        _ => None,
    };

    at.or(input.remembered).or(own).map(Some)
}

/// A flag's node is known only once the line parsed: `quest accept --force`.
fn refused_flag(op: &AdminOp, permissions: &PermissionSet) -> Option<PermissionNode> {
    let node = flag_node(op.op.as_ref()?)?;
    let node = PermissionNode::parse(node).expect("flag nodes are valid nodes");

    (!permissions.allows(&node)).then_some(node)
}

/// Another game's node is checked as the registry checks ours: it may come from an older build.
fn command_node(node: &str) -> Option<PermissionNode> {
    let parsed = PermissionNode::parse(node).ok()?;
    registry::is_command_node(node).then_some(parsed)
}

/// `None` for a line with no command once a leading `/` or `!` is dropped.
fn split(mut words: Vec<String>) -> Option<Line> {
    let first = words.first()?;
    let name = first.strip_prefix(['/', '!']).unwrap_or(first).to_owned();
    words.remove(0);
    let name = match name.is_empty() {
        true if words.is_empty() => return None,
        true => words.remove(0),
        false => name,
    };

    Some(Line { name, args: words })
}

fn at_uid(word: &str) -> Option<Uid> {
    let digits = word.strip_prefix('@')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse().ok().map(Uid)
}

fn parse(parser: OpParser, args: &[String], names: &Names<'_>) -> Result<AdminOp, ArgError> {
    let mut reader = ArgReader::new(args);
    let op = parser(&mut reader, names)?;
    reader.finish()?;

    Ok(op)
}

fn read_all<T>(
    args: &[String],
    read: impl FnOnce(&mut ArgReader<'_>) -> Result<T, ArgError>,
) -> Result<T, ArgError> {
    let mut reader = ArgReader::new(args);
    let value = read(&mut reader)?;
    reader.finish()?;

    Ok(value)
}

/// The canonical name, never the typed token: node and the target game match names only.
fn custom(name: &str, args: Vec<String>) -> AdminOp {
    let op = CustomOp { name: name.to_owned(), args, ..CustomOp::default() };
    AdminOp {
        op: Some(admin_op::Op::Custom(op)),
        ..AdminOp::default()
    }
}

fn invalid(error: ArgError, usage: Option<&'static str>) -> LineResult {
    LineResult::Invalid { error: error.to_string(), usage }
}

fn target(spec: &CommandSpec, args: &[String]) -> LineResult {
    let usage = Some(spec.usage);
    let chosen = match args {
        [word] if word.eq_ignore_ascii_case("off") => None,
        [word] => match word.parse() {
            Ok(uid) => Some(Uid(uid)),
            Err(_) => return invalid(not_a_uid(word), usage),
        },
        [] => return invalid(ArgError::Missing("uid"), usage),
        [_, extra, ..] => return invalid(ArgError::TrailingArgs(extra.clone()), usage),
    };

    LineResult::SetTarget(chosen)
}

fn not_a_uid(word: &str) -> ArgError {
    ArgError::NotANumber { what: "uid", got: word.to_owned() }
}

/// Nodes other plans' code checks rather than a command's, listed by `help` when held.
const OTHER_NODES: &[(&str, &str)] = &[
    #[cfg(feature = "feature-widget")]
    (
        open_shen_feature_widget::cooldown::IGNORE_CD_NODE,
        "a quick use may skip the widget cooldown",
    ),
];

/// `help`: every command the caller may run, or one command's usage.
fn help(registry: &CommandRegistry, input: &LineInput<'_>, args: &[String]) -> LineResult {
    if let [name] = args {
        let lines = match (registry.get(name), input.remote.get(name)) {
            (Some(spec), _) => vec![spec.usage.to_owned(), spec.summary.to_owned()],
            (None, Some((info, _, _))) => vec![info.usage.clone()],
            (None, None) => return LineResult::Unknown(name.clone()),
        };
        return LineResult::Reply(lines);
    }

    let allowed =
        |node: &str| PermissionNode::parse(node).is_ok_and(|node| input.permissions.allows(&node));
    let mut lines: Vec<String> = registry
        .visible_to(allowed)
        .map(|spec| format!("{}  {}", spec.usage, spec.summary))
        .collect();
    for info in input.remote.rows() {
        if registry.get(&info.name).is_none() && allowed(&info.node) {
            lines.push(info.usage.clone());
        }
    }

    let held: Vec<String> = OTHER_NODES
        .iter()
        .filter(|(node, _)| allowed(node))
        .map(|(node, summary)| format!("{node}  {summary}"))
        .collect();
    if !held.is_empty() {
        lines.push("other nodes:".to_owned());
        lines.extend(held);
    }

    LineResult::Reply(lines)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use open_shen_ecs::prelude::{Entity, World};
    use open_shen_resources::{Lang, NameIndex, NameKind, NameRow, QuestTables};
    use open_shen_transport::ServerId;
    use open_shen_transport::admin::QuestOp;
    use open_shen_transport::proto::{
        CommandInfo, CommandTargetRule, ListCommandsRsp, RegisteredCommand, SetPermissionsReq,
    };

    use super::*;
    use crate::console::commands;

    const ME: Uid = Uid(100_000_001);
    const OTHER: Uid = Uid(100_000_002);

    fn rain(_: &mut World, _: Entity, _: &[String]) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }

    fn registry() -> CommandRegistry {
        let mut specs = commands::stock();
        specs.push(CommandSpec {
            name: "rain",
            aliases: &["drizzle"],
            usage: "rain <seconds>",
            summary: "start rain",
            node: Some("command.rain"),
            target: TargetRule::Online,
            kind: SpecKind::Custom(rain),
        });

        CommandRegistry::new(specs).unwrap()
    }

    fn index() -> NameIndex {
        let rows = vec![NameRow {
            kind: NameKind::Item,
            id: 104013,
            name: "Mystic Enhancement Ore".to_owned(),
        }];
        NameIndex::from_rows(BTreeMap::from([(Lang::En, rows)]))
    }

    fn remote() -> RemoteCommands {
        let info = CommandInfo {
            name: "snow".to_owned(),
            aliases: vec!["flurry".to_owned()],
            usage: "snow <seconds>".to_owned(),
            node: "command.snow".to_owned(),
            target: CommandTargetRule::PLAYER,
            ..CommandInfo::default()
        };
        let listing = ListCommandsRsp {
            commands: vec![RegisteredCommand {
                info: Some(info),
                server_ids: vec![2],
                ..RegisteredCommand::default()
            }],
            ..ListCommandsRsp::default()
        };

        RemoteCommands::from_listing(listing).unwrap()
    }

    fn console() -> Caller {
        Caller::Console { server: ServerId::new(1).unwrap() }
    }

    /// Runs `line` for `caller` holding `held`, with `remembered` as the remembered target.
    fn run(caller: Caller, held: &str, remembered: Option<Uid>, line: &str) -> LineResult {
        let (index, remote, quests) = (index(), remote(), QuestTables::default());
        let permissions = PermissionSet::parse(held).unwrap();
        let input = LineInput {
            caller,
            permissions: &permissions,
            remembered,
            names: Names { index: &index, lang: Lang::En, quests: &quests },
            remote: &remote,
            line,
        };

        run_line(&registry(), input)
    }

    fn as_console(line: &str) -> LineResult {
        run(console(), "*", None, line)
    }

    fn as_me(held: &str, line: &str) -> LineResult {
        run(Caller::Player(ME), held, None, line)
    }

    fn routed(result: LineResult) -> AdminRequest {
        match result {
            LineResult::Route(request) => request,
            other => panic!("expected a route, got {other:?}"),
        }
    }

    fn op_of(result: LineResult) -> admin_op::Op {
        routed(result).op.op.unwrap()
    }

    fn is_denied(result: &LineResult, node: &str) -> bool {
        let LineResult::Denied { node: refused, .. } = result else {
            return false;
        };
        refused.as_str() == node
    }

    #[test]
    fn a_leading_slash_or_bang_is_ignored() {
        for line in [
            "give 202 @100000002",
            "/give 202 @100000002",
            "!give 202 @100000002",
        ] {
            let request = routed(as_console(line));
            assert_eq!(request.target, Some(OTHER), "{line}");
        }
    }

    #[test]
    fn an_at_uid_anywhere_sets_the_target() {
        for line in [
            "give @100000002 202 5",
            "give 202 5 @100000002",
            "give 202 @100000002 5",
        ] {
            let request = routed(as_console(line));
            assert_eq!(request.target, Some(OTHER), "{line}");
            let admin_op::Op::GrantItems(grant) = request.op.op.unwrap() else {
                panic!("not a grant");
            };
            assert_eq!(grant.items[0].count, 5, "{line}");
        }
    }

    #[test]
    fn a_player_without_a_target_targets_themselves() {
        let request = routed(as_me("command.give", "give 202"));
        assert_eq!(request.target, Some(ME));
        assert_eq!(request.caller, Caller::Player(ME));
    }

    #[test]
    fn a_remembered_target_is_used_until_target_off() {
        assert_eq!(
            as_console("target 100000002"),
            LineResult::SetTarget(Some(OTHER))
        );
        assert_eq!(as_console("t off"), LineResult::SetTarget(None));
        let remembered = routed(run(console(), "*", Some(OTHER), "give 202"));
        assert_eq!(remembered.target, Some(OTHER));
        let overridden = routed(run(console(), "*", Some(OTHER), "give 202 @100000001"));
        assert_eq!(overridden.target, Some(ME));
        let bad = as_console("target someone");
        assert!(matches!(bad, LineResult::Invalid { .. }), "{bad:?}");
    }

    #[test]
    fn a_stdin_line_without_a_target_for_a_player_command_is_refused() {
        assert_eq!(
            as_console("give 202"),
            LineResult::Invalid {
                error: "missing @uid".to_owned(),
                usage: Some("give <item_id> [count]"),
            }
        );
    }

    #[test]
    fn targeting_another_player_needs_the_others_node() {
        assert!(is_denied(
            &as_me("command.give", "give 202 @100000002"),
            "command.give.others"
        ));
        let own = routed(as_me("command.give", "give 202 @100000001"));
        assert_eq!(own.target, Some(ME));
        let others = as_me("command.give,command.give.others", "give 202 @100000002");
        assert_eq!(routed(others).target, Some(OTHER));
    }

    #[test]
    fn force_needs_its_own_node() {
        let forced = "quest accept 35501 --force";
        assert!(is_denied(
            &as_me("command.quest", forced),
            "command.quest.force"
        ));
        assert!(is_denied(
            &as_me("command.*,-command.quest.force", forced),
            "command.quest.force"
        ));
        let plain = op_of(as_me("command.quest", "quest accept 35501"));
        assert!(matches!(
            plain,
            admin_op::Op::Quest(QuestOp { force: false, .. })
        ));
        let granted = op_of(as_me("command.quest,command.quest.force", forced));
        assert!(matches!(
            granted,
            admin_op::Op::Quest(QuestOp { force: true, .. })
        ));
    }

    #[test]
    fn a_negated_node_refuses_what_a_wildcard_grants() {
        let held = "command.*,-command.give.others";
        assert!(is_denied(
            &as_me(held, "give 202 @100000002"),
            "command.give.others"
        ));
        assert_eq!(routed(as_me(held, "give 202")).target, Some(ME));
        assert!(is_denied(&as_me("-command.tp,*", "tp 1 2 3"), "command.tp"));
    }

    #[test]
    fn a_player_without_any_permission_is_refused_the_command_node() {
        let refused = as_me("", "give 202 1000");
        assert_eq!(
            refused,
            LineResult::Denied {
                command: "give".to_owned(),
                target: Some(ME),
                node: PermissionNode::parse("command.give").unwrap(),
            }
        );
    }

    #[test]
    fn the_console_needs_no_permission_nodes_beyond_its_star() {
        let request = routed(as_console("spawn monster 21010101 @100000002"));
        assert_eq!(request.caller, console());
    }

    #[test]
    fn a_local_custom_command_travels_by_its_canonical_name() {
        let op = op_of(as_console("DRIZZLE 30 @100000002"));
        let admin_op::Op::Custom(CustomOp { name, args, .. }) = op else {
            panic!("not a custom op");
        };
        assert_eq!((name.as_str(), args), ("rain", vec!["30".to_owned()]));
    }

    #[test]
    fn a_remote_custom_command_parses_with_its_reported_node() {
        let op = op_of(as_console("flurry 30 @100000002"));
        let admin_op::Op::Custom(CustomOp { name, .. }) = op else {
            panic!("not a custom op");
        };

        assert_eq!(name, "snow");
        assert!(is_denied(&as_me("command.give", "snow 30"), "command.snow"));
        let own = routed(as_me("command.snow", "snow 30"));
        assert_eq!(own.target, Some(ME));
    }

    #[test]
    fn a_local_command_runs_here_after_its_permission_check() {
        assert!(is_denied(
            &as_me("command.give", "quest-report --live"),
            "command.questreport"
        ));

        let local = as_console("questreport --live --json");

        let LineResult::Local { command, args, .. } = local else {
            panic!("expected a local run, got {local:?}");
        };

        assert_eq!(command, "quest-report");
        assert_eq!(args, ["--live", "--json"]);
    }

    #[test]
    fn a_local_command_with_bad_arguments_answers_its_usage_before_it_runs() {
        let usage = Some("quest-report --live [--json] [--main <id>]");
        for (line, error) in [
            ("quest-report", "missing --live"),
            ("quest-report --live --main", "missing main_id"),
            ("quest-report --live --verbose", "unexpected --verbose"),
            ("quest-report --live @100000002", "unexpected @100000002"),
        ] {
            let error = error.to_owned();
            assert_eq!(
                as_console(line),
                LineResult::Invalid { error, usage },
                "{line}"
            );
        }
    }

    #[cfg(feature = "feature-gacha")]
    #[test]
    fn gacha_reload_runs_here_and_refuses_any_other_action() {
        let usage = Some("gacha reload");

        let local = as_console("gacha RELOAD");

        assert!(matches!(local, LineResult::Local { command: "gacha", .. }));
        for (line, error) in [
            ("gacha", "missing action"),
            ("gacha reset", "unknown choice reset"),
            ("gacha reload now", "unexpected now"),
        ] {
            let error = error.to_owned();
            assert_eq!(
                as_console(line),
                LineResult::Invalid { error, usage },
                "{line}"
            );
        }

        assert!(is_denied(
            &as_me("command.give", "gacha reload"),
            "command.gacha"
        ));
    }

    #[test]
    fn an_account_command_needs_the_admin_node_and_parses_its_call() {
        let admin = "admin.account.permissions";
        assert!(is_denied(
            &as_me("command.*", "permission set 7 command.give"),
            admin
        ));

        let call = as_me(admin, "perm set 7 command.give");

        let set = SetPermissionsReq {
            account_id: 7,
            permissions: "command.give".to_owned(),
            ..SetPermissionsReq::default()
        };

        assert_eq!(call, LineResult::Account(AccountCall::Set(set)));
        assert_eq!(
            as_me(admin, "permission set 7"),
            LineResult::Invalid {
                error: "missing permissions".to_owned(),
                usage: Some("permission set <account_id> <P,...> | permission replace <FROM> <TO>"),
            }
        );
    }

    #[test]
    fn server_wide_commands_route_without_a_target_or_the_others_node() {
        let list = routed(as_me("command.list", "list"));
        assert_eq!(list.target, None);
        assert!(matches!(list.op.op, Some(admin_op::Op::OnlineCount(_))));

        let banner = routed(as_me(
            "command.announce",
            "announce 30 ask @100000002 for help",
        ));
        assert_eq!(banner.target, None);
        let Some(admin_op::Op::Announce(announce)) = banner.op.op else {
            panic!("not an announce");
        };

        assert_eq!(announce.text, "ask @100000002 for help");

        let grant = "permission set 7 @5";
        let set = SetPermissionsReq {
            account_id: 7,
            permissions: "@5".to_owned(),
            ..SetPermissionsReq::default()
        };

        assert_eq!(
            as_console(grant),
            LineResult::Account(AccountCall::Set(set))
        );
    }

    #[test]
    fn mail_and_kick_for_another_player_need_their_others_nodes() {
        assert!(is_denied(
            &as_me("command.mail", "mail hi there @100000002"),
            "command.mail.others"
        ));
        assert!(is_denied(
            &as_me("command.kick", "kick @100000002"),
            "command.kick.others"
        ));
        let mail = routed(as_me("command.mail", "mail hi there"));
        assert_eq!(mail.target, Some(ME));
    }

    #[test]
    fn an_unknown_name_everywhere_is_unknown() {
        assert_eq!(
            as_console("hail 30"),
            LineResult::Unknown("hail".to_owned())
        );
    }

    #[test]
    fn a_parse_error_replies_with_the_usage() {
        assert_eq!(
            as_console("give 202 ten @100000002"),
            LineResult::Invalid {
                error: "count must be a number, got ten".to_owned(),
                usage: Some("give <item_id> [count]"),
            }
        );
        assert_eq!(
            as_console(r#"give "202"#),
            LineResult::Invalid { error: "unclosed quote".to_owned(), usage: None }
        );
    }

    #[test]
    fn help_lists_only_the_commands_the_caller_may_run() {
        let LineResult::Reply(lines) = as_me("command.give", "help") else {
            panic!("help replies");
        };

        let names: Vec<&str> = lines
            .iter()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert_eq!(names, ["help", "target", "give"]);
        let LineResult::Reply(lines) = as_console("? spawn") else {
            panic!("help replies");
        };

        assert_eq!(
            lines[0],
            "spawn monster <id> [count [level [affix_id...]]] [--ahead <m>] \
             | spawn gadget <id> [count] [--ahead <m>]"
        );
        let LineResult::Reply(lines) = as_console("help") else {
            panic!("help replies");
        };

        assert!(lines.iter().any(|line| line.starts_with("snow <seconds>")));
    }

    #[cfg(feature = "feature-widget")]
    #[test]
    fn help_lists_the_other_nodes_the_caller_holds() {
        let LineResult::Reply(console) = as_console("help") else {
            panic!("help replies");
        };

        let LineResult::Reply(player) = as_me("command.give", "help") else {
            panic!("help replies");
        };

        let at = console.iter().position(|line| line == "other nodes:");
        let node = at.map(|at| console[at + 1].as_str());
        assert!(node.is_some_and(|node| node.starts_with("testing.widget.ignore_cd  ")));
        assert!(!player.iter().any(|line| line == "other nodes:"));
    }

    #[test]
    fn an_empty_line_says_how_to_get_help() {
        assert_eq!(
            as_console("  /  "),
            LineResult::Reply(vec!["type help for the commands".to_owned()])
        );
    }

    #[test]
    fn render_prints_the_lines_or_one_error() {
        let outcome = AdminOutcome {
            lines: vec!["gave 5 x 202 to 100000001".to_owned()],
        };
        assert_eq!(render(Ok(outcome)), ["gave 5 x 202 to 100000001"]);
        assert_eq!(render(Ok(AdminOutcome::default())), ["ok"]);
        assert_eq!(
            render(Err(AdminError::PlayerOffline(ME))),
            ["error: player 100000001 is offline"]
        );
    }
}
