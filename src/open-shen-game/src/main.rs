use std::process::ExitCode;

use open_shen_game::console::serve_with_stdin;
use open_shen_game::{GameBuilder, load_config};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main(
        ServiceKind::Game,
        load_config,
        |config, broker, shutdown| async move {
            let game = GameBuilder::stock().build()?;
            serve_with_stdin(game, config, broker, shutdown).await
        },
    )
}
