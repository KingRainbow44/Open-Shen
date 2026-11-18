use std::process::ExitCode;
use std::sync::Arc;

use open_shen_game::{GameServer, load_config, stock_registry};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main(
        ServiceKind::Game,
        load_config,
        |config, broker, shutdown| {
            let registry = stock_registry().expect("the stock plugins register each handler once");
            GameServer::new(Arc::new(registry)).run(config, broker, shutdown)
        },
    )
}
