//! `/api/v1` through `api::router` on in-memory SQLite; one module per endpoint group.

mod account;
mod email;
mod foundation;
mod game_login;
mod harness;
mod password;
#[cfg(feature = "plugins")]
mod plugins;
mod session;
mod social;
