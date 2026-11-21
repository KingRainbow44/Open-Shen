use std::process::ExitCode;

use open_shen_game::console::serve_with_stdin;
use open_shen_game::{GameBuilder, load_config, quest_report, watcher_report};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        Some(first) if first == quest_report::SUBCOMMAND => return quest_report::run(args),
        Some(first) if first == watcher_report::SUBCOMMAND => return watcher_report::run(args),
        _ => {}
    }

    open_shen_bootstrap::main(
        ServiceKind::Game,
        load_config,
        |config, broker, shutdown| async move {
            let game = GameBuilder::stock().build()?;
            serve_with_stdin(game, config, broker, shutdown).await
        },
    )
}
