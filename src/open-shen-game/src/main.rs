use std::process::ExitCode;

use open_shen_game::frontend::console::serve_with_stdin;
use open_shen_game::report::{quest, watcher};
use open_shen_game::{GameBuilder, load_config};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match args.next() {
        Some(first) if first == quest::SUBCOMMAND => return quest::run(args),
        Some(first) if first == watcher::SUBCOMMAND => return watcher::run(args),
        _ => {}
    }

    open_shen_bootstrap::main_with(
        ServiceKind::Game,
        PREPARE,
        load_config,
        |config, broker, shutdown| async move {
            let game = GameBuilder::stock()
                .plugins(&config.plugins, broker.identity())
                .build()?;
            serve_with_stdin(game, config, broker, shutdown).await
        },
    )
}

#[cfg(feature = "plugins")]
const PREPARE: Option<open_shen_bootstrap::Prepare> = Some(open_shen_plugin_host::admit);
#[cfg(not(feature = "plugins"))]
const PREPARE: Option<open_shen_bootstrap::Prepare> = None;
