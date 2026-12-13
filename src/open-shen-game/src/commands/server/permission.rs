//! `permission set|replace`: account grants through the router's guard.

use open_shen_command_dispatch::AccountCall;
use open_shen_commands::{ArgType, Args, CommandDef, Failure, arg, command, literal};
use open_shen_transport::proto::{ReplacePermissionsReq, SetPermissionsReq};

use crate::commands::line::handler::Handler;

pub(in crate::commands) fn permission() -> CommandDef<Handler> {
    let set = || ArgType::word("<node,...>");

    command("permission", "admin.account.permissions")
        .alias("perm")
        .summary("Set an account's permissions, or swap one set for another on every account.")
        .then(
            literal("set")
                .summary("Replace one account's permissions.")
                .then(
                    arg("account", ArgType::int(0, i64::from(u32::MAX)))
                        .then(arg("permissions", set()).runs(Handler::Account(set_call))),
                ),
        )
        .then(
            literal("replace")
                .summary("Swap one permission set for another on every account holding it.")
                .then(
                    arg("from", set()).then(arg("to", set()).runs(Handler::Account(replace_call))),
                ),
        )
}

/// The sets travel as typed, and the router parses them and refuses one that does not.
fn set_call(args: &Args) -> Result<AccountCall, Failure> {
    Ok(AccountCall::Set(SetPermissionsReq {
        account_id: args.u32("account")?,
        permissions: args.str("permissions")?.to_owned(),
        ..SetPermissionsReq::default()
    }))
}

fn replace_call(args: &Args) -> Result<AccountCall, Failure> {
    Ok(AccountCall::Replace(ReplacePermissionsReq {
        from: args.str("from")?.to_owned(),
        to: args.str("to")?.to_owned(),
        ..ReplacePermissionsReq::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::testing::{Ran, refused, run, run_as};

    fn call(line: &str) -> AccountCall {
        match run(permission(), line) {
            Ran::Account(call) => call,
            Ran::Refused(lines) => panic!("{line} was refused: {lines:?}"),
            _ => panic!("{line} made no account call"),
        }
    }

    #[test]
    fn permission_set_and_replace_make_account_calls() {
        let set = AccountCall::Set(SetPermissionsReq {
            account_id: 7,
            permissions: "command.*,-command.give.others".to_owned(),
            ..SetPermissionsReq::default()
        });
        let replace = AccountCall::Replace(ReplacePermissionsReq {
            from: String::new(),
            to: "command.give".to_owned(),
            ..ReplacePermissionsReq::default()
        });

        assert_eq!(call("permission set 7 command.*,-command.give.others"), set);
        assert_eq!(call(r#"perm replace "" command.give"#), replace);
    }

    #[test]
    fn permission_set_runs_on_its_own_subcommand_node_without_replace() {
        let held = "admin.account.permissions.set";

        let set = run_as(permission(), held, "permission set 7 command.give");
        let replace = run_as(permission(), held, r#"perm replace "" command.give"#);

        assert!(matches!(set, Ran::Account(AccountCall::Set(_))));
        assert!(matches!(replace, Ran::Refused(_)));
    }

    #[test]
    fn permission_refuses_an_unknown_verb_a_bad_account_and_a_split_set() {
        for line in [
            "permission grant 7 command.give",
            "permission set seven command.give",
            "permission set 7",
            "permission set 7 command.give command.tp",
        ] {
            assert!(refused(permission(), line).starts_with("Error: "), "{line}");
        }
    }
}
