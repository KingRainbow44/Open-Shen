use std::process::ExitCode;

use open_shen_game::{GameBuilder, GameError, load_config};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main(
        ServiceKind::Game,
        load_config,
        |config, broker, shutdown| async move {
            let game = GameBuilder::stock().build()?;
            game.run(config, broker, shutdown).await?;
            Ok::<(), GameError>(())
        },
    )
}
