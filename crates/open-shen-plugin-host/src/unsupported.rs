//! Answering stubs for the imports we don't serve, so a plugin importing them all loads.

use crate::state::InstanceState;
use crate::wit::http::HttpResponse;
use crate::wit::types::HostError;
use crate::wit::{events, http, replies, types};

pub(crate) fn unsupported(name: &str) -> HostError {
    HostError::Unavailable(format!("{name} is not supported on this server yet"))
}

impl types::Host for InstanceState {}

impl events::Host for InstanceState {}

impl replies::Host for InstanceState {}

impl http::Host for InstanceState {
    fn route(&mut self, _prefix: String) -> Result<(), HostError> {
        Err(unsupported("http.route"))
    }

    fn respond(&mut self, _request_id: u64, _response: HttpResponse) -> Result<(), HostError> {
        Err(unsupported("http.respond"))
    }
}
