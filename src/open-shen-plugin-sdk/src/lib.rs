//! The Rust guest SDK for Open Shen server plugins: `open-shen:plugin` bindings and `Plugin`.

// Generated code: WIT functions with many parameters become Rust functions with as many.
#[allow(clippy::too_many_arguments)]
pub mod bindings {
    wit_bindgen::generate!({
        world: "plugin",
        pub_export_macro: true,
    });
}

mod builders;
pub mod later;
mod plugin;
pub mod prelude;
mod task;

pub use bindings::open_shen::plugin::{
    commands, events, game, host, http, messages, metrics, packets, replies, script, storage, types,
};
pub use plugin::{Init, Plugin};
pub use task::{Ticket, spawn};

/// Exports a `Plugin` implementation as the component's `open-shen:plugin` world.
#[macro_export]
macro_rules! export_plugin {
    ($plugin:ident) => {
        $crate::bindings::export!($plugin with_types_in $crate::bindings);
    };
}
