//! Imports linked so a plugin importing the whole world loads; each answers, never traps.

use crate::state::InstanceState;
use crate::wit::http::HttpResponse;
use crate::wit::messages::Target;
use crate::wit::packets::{Direction, PacketTarget};
use crate::wit::script::LuaValues;
use crate::wit::types::HostError;
use crate::wit::{events, http, messages, packets, replies, script, types};

pub(crate) fn unsupported(name: &str) -> HostError {
    HostError::Unavailable(format!("{name} is not supported on this server yet"))
}

impl types::Host for InstanceState {}

impl events::Host for InstanceState {}

impl replies::Host for InstanceState {}

impl packets::Host for InstanceState {
    fn subscribe(&mut self, _name: String, _direction: Direction) -> Result<(), HostError> {
        Err(unsupported("packets.subscribe"))
    }

    fn kind_of(&mut self, _name: String) -> Option<u16> {
        None
    }

    fn name_of(&mut self, _kind: u16) -> Option<String> {
        None
    }

    fn send_to_client(
        &mut self,
        _target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> Result<(), HostError> {
        Err(unsupported("packets.send-to-client"))
    }

    fn inject_from_client(
        &mut self,
        _target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> Result<(), HostError> {
        Err(unsupported("packets.inject-from-client"))
    }
}

impl messages::Host for InstanceState {
    fn send(
        &mut self,
        _to_plugin: String,
        _target: Target,
        _channel: String,
        _payload: Vec<u8>,
    ) -> Result<(), HostError> {
        Err(unsupported("messages.send"))
    }

    fn request(
        &mut self,
        _to_plugin: String,
        _target: Target,
        _channel: String,
        _payload: Vec<u8>,
        _timeout_ms: u32,
    ) -> Result<u64, HostError> {
        Err(unsupported("messages.request"))
    }
}

impl script::Host for InstanceState {
    fn call(&mut self, _name: String, _args: LuaValues) -> Result<LuaValues, HostError> {
        Err(unsupported("script.call"))
    }

    fn define(&mut self, _name: String) -> Result<(), HostError> {
        Err(unsupported("script.define"))
    }
}

impl http::Host for InstanceState {
    fn route(&mut self, _prefix: String) -> Result<(), HostError> {
        Err(unsupported("http.route"))
    }

    fn respond(&mut self, _request_id: u64, _response: HttpResponse) -> Result<(), HostError> {
        Err(unsupported("http.respond"))
    }
}
