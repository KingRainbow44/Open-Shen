//! Runs parsed command lines: aims, routes or runs them, and audits what the router never sees.

mod audit;
mod dispatch;
mod expand;
mod hook;
mod outcome;
mod remote;

pub use dispatch::{Dispatcher, Executed, Line, TargetChange};
pub use hook::{AccountCall, BoxFuture, Call, Hooks, Prepared, Ran};
