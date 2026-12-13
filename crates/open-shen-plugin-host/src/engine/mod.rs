pub(crate) mod cache;
pub(crate) mod sandbox;
pub(crate) mod wasi_io;

use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use wasmtime::component::{HasSelf, Linker};
use wasmtime::{Config, Engine};

use crate::instance::state::InstanceState;
use crate::wit::Plugin;

/// One epoch tick, the unit wasmtime counts call deadlines in.
pub(crate) const EPOCH_TICK: Duration = Duration::from_millis(1);

/// The process's one engine, shared by every host in an all-in-one, with its epoch ticker.
pub(crate) fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut config = Config::new();
        config.wasm_component_model(true).epoch_interruption(true);
        let engine = Engine::new(&config).expect("the plugin engine config is valid");

        let ticker = engine.clone();
        thread::Builder::new()
            .name("plugin-epoch".into())
            .spawn(move || {
                loop {
                    thread::sleep(EPOCH_TICK);
                    ticker.increment_epoch();
                }
            })
            .expect("the epoch ticker thread starts");

        engine
    })
}

/// Locked-down WASI 0.2 with `wasi:http` and the whole `open-shen:plugin` world.
///
/// Any other import fails the load.
pub(crate) fn linker() -> &'static Linker<InstanceState> {
    static LINKER: OnceLock<Linker<InstanceState>> = OnceLock::new();
    LINKER.get_or_init(|| {
        let mut linker = Linker::new(engine());
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).expect("WASI links once");
        wasi_io::shadow(&mut linker).expect("the plugin `wasi:io` links once");
        wasmtime_wasi_http::p2::add_only_http_to_linker_sync(&mut linker)
            .expect("`wasi:http` links once");
        Plugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)
            .expect("the plugin world links once");

        linker
    })
}

/// Zero ticks has already elapsed: the first epoch check traps.
pub(crate) fn deadline_ticks(deadline: Duration) -> u64 {
    let ticks = deadline.as_nanos() / EPOCH_TICK.as_nanos();
    u64::try_from(ticks).unwrap_or(u64::MAX)
}
