use crate::bindings::Guest;
use crate::commands::{self, CommandCall, CommandReply, CommandSpec};
use crate::events::{Check, CheckKind, Event, EventKind, Mode, Verdict};
use crate::host;
use crate::http::{HttpReply, HttpRequest, HttpResponse};
use crate::messages::Message;
use crate::packets::{self, Direction, PacketAction, PacketTarget};
use crate::replies::Reply;
use crate::script::{self, LuaValues, ScriptContext};
use crate::types::{Context, HostError, InstanceKind};

const HTTP_NOT_FOUND: u16 = 404;

/// A server plugin, whose methods default to doing nothing, allowing or passing.
pub trait Plugin {
    fn init(_cx: &Init) -> Result<(), String> {
        Ok(())
    }

    fn on_event(_event: Event) {}

    fn on_check(_check: Check) -> Verdict {
        Verdict::Allow
    }

    fn on_packet(
        _direction: Direction,
        _target: PacketTarget,
        _kind: u16,
        _body: Vec<u8>,
    ) -> PacketAction {
        PacketAction::Pass
    }

    fn on_message(_message: Message) {}

    fn on_request(_message: Message) -> Result<Vec<u8>, String> {
        Err("no request handler".to_string())
    }

    /// Only the replies no `Ticket` waits for.
    fn on_reply(_ticket: u64, _reply: Reply) {}

    fn on_timer(_id: u64, _tag: u64) {}

    fn on_command(_call: CommandCall) -> CommandReply {
        CommandReply::error("This plugin has no command handler.")
    }

    fn on_script_call(
        _name: String,
        _cx: ScriptContext,
        _args: LuaValues,
    ) -> Result<LuaValues, String> {
        Err("no script handler".to_string())
    }

    fn on_http(_request: HttpRequest) -> HttpReply {
        HttpReply::Response(HttpResponse {
            status: HTTP_NOT_FOUND,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }

    fn on_snapshot() -> Vec<u8> {
        Vec::new()
    }

    fn on_restore(_state: Vec<u8>) {}

    fn on_unload() {}
}

/// What `Plugin::init` registers through.
///
/// Only the service instance's registrations reach the host.
pub struct Init {
    config: String,
    context: Context,
}

impl Init {
    pub fn config(&self) -> &str {
        &self.config
    }

    pub fn context(&self) -> &Context {
        &self.context
    }

    pub fn listen(&self, kind: EventKind, mode: Mode) -> Result<(), HostError> {
        if !self.registers() {
            return Ok(());
        }
        host::subscribe(kind, mode)
    }

    pub fn check(&self, kind: CheckKind) -> Result<(), HostError> {
        if !self.registers() {
            return Ok(());
        }
        host::subscribe_check(kind)
    }

    pub fn command(&self, spec: CommandSpec) -> Result<(), HostError> {
        if !self.registers() {
            return Ok(());
        }
        commands::register(&spec)
    }

    /// `name` is the base message's snake-case name, such as `private_chat_notify`.
    pub fn packet(&self, name: &str, direction: Direction) -> Result<(), HostError> {
        if !self.registers() {
            return Ok(());
        }
        packets::subscribe(name, direction)
    }

    /// Adds `ScriptLib.<name>` for scene Lua, answered by `Plugin::on_script_call`.
    pub fn define(&self, name: &str) -> Result<(), HostError> {
        if !self.registers() {
            return Ok(());
        }
        script::define(name)
    }

    fn registers(&self) -> bool {
        matches!(self.context.instance, InstanceKind::Service)
    }
}

impl From<HostError> for String {
    fn from(error: HostError) -> Self {
        format!("{error:?}")
    }
}

impl<P: Plugin> Guest for P {
    fn init(config: String) -> Result<(), String> {
        let cx = Init { config, context: host::context() };
        <P as Plugin>::init(&cx)
    }

    fn on_event(event: Event) {
        <P as Plugin>::on_event(event);
    }

    fn on_check(check: Check) -> Verdict {
        <P as Plugin>::on_check(check)
    }

    fn on_packet(
        direction: Direction,
        target: PacketTarget,
        kind: u16,
        body: Vec<u8>,
    ) -> PacketAction {
        <P as Plugin>::on_packet(direction, target, kind, body)
    }

    fn on_message(message: Message) {
        <P as Plugin>::on_message(message);
    }

    fn on_request(message: Message) -> Result<Vec<u8>, String> {
        <P as Plugin>::on_request(message)
    }

    fn on_reply(ticket: u64, reply: Reply) {
        if let Some(reply) = crate::task::resolve(ticket, reply) {
            <P as Plugin>::on_reply(ticket, reply);
        }
    }

    fn on_timer(id: u64, tag: u64) {
        <P as Plugin>::on_timer(id, tag);
    }

    fn on_command(call: CommandCall) -> CommandReply {
        <P as Plugin>::on_command(call)
    }

    fn on_script_call(
        name: String,
        cx: ScriptContext,
        args: LuaValues,
    ) -> Result<LuaValues, String> {
        <P as Plugin>::on_script_call(name, cx, args)
    }

    fn on_http(request: HttpRequest) -> HttpReply {
        <P as Plugin>::on_http(request)
    }

    fn on_snapshot() -> Vec<u8> {
        <P as Plugin>::on_snapshot()
    }

    fn on_restore(state: Vec<u8>) {
        <P as Plugin>::on_restore(state);
    }

    fn on_unload() {
        <P as Plugin>::on_unload();
    }
}
