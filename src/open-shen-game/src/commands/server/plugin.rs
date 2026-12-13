//! `plugin list|enable|disable|reload`: the server plugins of this process, on every role in it.

use open_shen_commands::{
    ArgType, Args, CommandDef, Failure, Reply, Status, arg, command, literal,
};
use open_shen_i18n::Locale;
use open_shen_plugin_host::{ConsoleCommand, run_console};

use crate::commands::line::handler::Handler;
use crate::runtime::RuntimeEnv;

/// Never asked about by a `command.run` checker, so a plugin can't keep itself running.
pub(crate) const NAME: &str = "plugin";

pub(in crate::commands) fn plugin() -> CommandDef<Handler> {
    let id = || arg("id", ArgType::word("<id>"));

    command(NAME, "admin.plugins")
        .summary("operator-plugin-console-summary")
        .then(
            literal("list")
                .summary("operator-plugin-console-list-summary")
                .runs(Handler::Local(list)),
        )
        .then(
            literal("enable")
                .summary("operator-plugin-console-enable-summary")
                .then(id().runs(Handler::Local(enable))),
        )
        .then(
            literal("disable")
                .summary("operator-plugin-console-disable-summary")
                .then(id().runs(Handler::Local(disable))),
        )
        .then(
            literal("reload")
                .summary("operator-plugin-console-reload-summary")
                .then(id().runs(Handler::Local(reload))),
        )
}

fn list(_: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    Ok(ran(&ConsoleCommand::List, args.locale()))
}

fn enable(_: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    let command = ConsoleCommand::Enable(args.str("id")?.to_owned());
    Ok(ran(&command, args.locale()))
}

fn disable(_: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    let command = ConsoleCommand::Disable(args.str("id")?.to_owned());
    Ok(ran(&command, args.locale()))
}

fn reload(_: &RuntimeEnv, args: Args) -> Result<Reply, Failure> {
    let command = ConsoleCommand::Reload(args.str("id")?.to_owned());
    Ok(ran(&command, args.locale()))
}

fn ran(command: &ConsoleCommand, locale: Locale) -> Reply {
    let (status, lines) = match run_console(command, locale) {
        Ok(lines) if *command == ConsoleCommand::List => (Status::Info, lines),
        Ok(lines) => (Status::Success, lines),
        Err(lines) => (Status::Error, lines),
    };

    Reply {
        status,
        lines: lines.into_iter().map(Into::into).collect(),
        breaks: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::line::registry::CommandRegistry;
    use crate::commands::testing::{Ran, line_required, refused, run};

    fn id_of(line: &str) -> Option<String> {
        let Ran::Local(args) = run(plugin(), line) else {
            panic!("{line} runs no local command");
        };

        args.str("id").ok().map(str::to_owned)
    }

    #[test]
    fn plugin_takes_list_or_a_subcommand_and_one_id() {
        assert_eq!(id_of("plugin list"), None);
        assert_eq!(id_of("plugin LIST"), None);
        for line in [
            "plugin enable greeter",
            "plugin disable greeter",
            "plugin reload greeter",
        ] {
            assert_eq!(id_of(line).as_deref(), Some("greeter"), "{line}");
        }
        for line in [
            "plugin",
            "plugin list greeter",
            "plugin enable",
            "plugin reload a b",
            "plugin unload greeter",
        ] {
            assert!(refused(plugin(), line).starts_with("Error: "), "{line}");
        }
    }

    #[test]
    fn each_subcommand_needs_the_node_of_its_admin_op() {
        let lines = [
            ("plugin list", "admin.plugins.list"),
            ("plugin enable greeter", "admin.plugins.enable"),
            ("plugin disable greeter", "admin.plugins.disable"),
            ("plugin reload greeter", "admin.plugins.reload"),
        ];

        for (line, node) in lines {
            assert_eq!(line_required(plugin(), line), [node], "{line}");
        }
    }

    #[test]
    fn the_summaries_come_from_the_locale_files() {
        let registry = CommandRegistry::new(vec![plugin()]).unwrap();
        let tree = &registry.trees().commands()[0];

        for locale in Locale::ALL {
            assert_eq!(
                tree.summary_in(locale),
                locale.text("operator-plugin-console-summary")
            );
        }
        assert_eq!(
            tree.summary_in(Locale::EnUs),
            "List, enable, disable or reload the server plugins of this process."
        );
    }
}
