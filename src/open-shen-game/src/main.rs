use std::process::ExitCode;
use std::sync::Arc;

use open_shen_ecs::prelude::Registrar;
use open_shen_game::{GameServer, load_config};
use open_shen_transport::ServiceKind;

fn main() -> ExitCode {
    open_shen_bootstrap::main(
        ServiceKind::Game,
        load_config,
        |config, broker, shutdown| {
            let registry = Registrar::new()
                .finish()
                .expect("a registrar with no plugins has nothing to conflict");
            GameServer::new(Arc::new(registry)).run(config, broker, shutdown)
        },
    )
}
