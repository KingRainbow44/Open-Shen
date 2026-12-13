//! Answering stubs for the imports we don't serve, so a plugin importing them all loads.

use crate::instance::state::InstanceState;
use crate::wit::types::HostError;
use crate::wit::{events, replies, types};

pub(crate) fn unsupported(name: &str) -> HostError {
    HostError::Unavailable(format!("{name} is not supported on this server yet"))
}

impl types::Host for InstanceState {}

impl events::Host for InstanceState {}

impl replies::Host for InstanceState {}
