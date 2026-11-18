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
            let mut registrar = Registrar::new();
            registrar.add(open_shen_game::login::plugin());
            let registry = registrar
                .finish()
                .expect("the game's own plugin registers each handler once");
            GameServer::new(Arc::new(registry)).run(config, broker, shutdown)
        },
    )
}
