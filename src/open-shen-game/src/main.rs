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
            registrar.add(open_shen_world_scene::PLUGIN);
            registrar.add(open_shen_player_core::PLUGIN);
            registrar.add(open_shen_game::login::plugin());
            registrar.add(open_shen_game::seam::PLUGIN);
            let registry = registrar
                .finish()
                .expect("the stock plugins register each handler once");
            GameServer::new(Arc::new(registry)).run(config, broker, shutdown)
        },
    )
}
