//! Imports linked so a plugin importing the whole world loads; each answers, never traps.

use crate::state::InstanceState;
use crate::wit::events::QuestState;
use crate::wit::game::{AdminOp, EntityInfo, OpError, OpOutcome, PlayerInfo};
use crate::wit::http::HttpResponse;
use crate::wit::messages::Target;
use crate::wit::packets::{Direction, PacketTarget};
use crate::wit::script::LuaValues;
use crate::wit::types::{HostError, Vec3};
use crate::wit::{events, game, http, messages, packets, replies, script, types};

pub(crate) fn unsupported(name: &str) -> HostError {
    HostError::Unavailable(format!("{name} is not supported on this server yet"))
}

impl types::Host for InstanceState {}

impl events::Host for InstanceState {}

impl replies::Host for InstanceState {}

impl game::Host for InstanceState {
    fn player(&mut self, _uid: u32) -> Result<Option<PlayerInfo>, HostError> {
        Err(unsupported("game.player"))
    }

    fn players_in_world(&mut self) -> Result<Vec<u32>, HostError> {
        Err(unsupported("game.players-in-world"))
    }

    fn entity(&mut self, _entity_id: u32) -> Result<Option<EntityInfo>, HostError> {
        Err(unsupported("game.entity"))
    }

    fn entities_near(
        &mut self,
        _scene_id: u32,
        _pos: Vec3,
        _radius: f32,
    ) -> Result<Vec<EntityInfo>, HostError> {
        Err(unsupported("game.entities-near"))
    }

    fn count_item(&mut self, _uid: u32, _item: u32) -> Result<u32, HostError> {
        Err(unsupported("game.count-item"))
    }

    fn quest_state_of(
        &mut self,
        _uid: u32,
        _quest_id: u32,
    ) -> Result<Option<QuestState>, HostError> {
        Err(unsupported("game.quest-state-of"))
    }

    fn run_op(&mut self, _uid: u32, _op: AdminOp) -> Result<OpOutcome, OpError> {
        Err(OpError::Unavailable(
            "game.run-op is not supported on this server yet".into(),
        ))
    }

    fn send_system_message(&mut self, _uid: u32, _text: String) -> Result<(), HostError> {
        Err(unsupported("game.send-system-message"))
    }
}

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
