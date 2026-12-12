//! Runs parsed command lines: aims, routes or runs them, and audits what the router never sees.

mod audit;
mod dispatch;
mod expand;
mod fan_out;
mod form;
mod hook;
mod online;
mod outcome;
mod remote;

pub use dispatch::{Dispatcher, Executed, Line, Remembers, TargetChange};
pub use hook::{AccountCall, Attempt, BoxFuture, Call, Hooks, Prepared, Ran};
