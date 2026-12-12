"""Python guest package for Open Shen server plugins, over componentize-py bindings."""

import inspect

import wit_world
from componentize_py_types import Err
from wit_world.imports import commands, events, host, http, packets, script, types
from wit_world.imports.commands import CommandCall, CommandOutput, CommandReply
from wit_world.imports.messages import Message
from wit_world.imports.replies import Reply

from . import later
from .tickets import Ticket, resolve, spawn

HTTP_NOT_FOUND = 404


class Plugin(wit_world.WitWorld):
    """Exports that do nothing, allow or pass; the app subclasses it as `WitWorld`."""

    def __init_subclass__(cls, **kwargs) -> None:
        super().__init_subclass__(**kwargs)
        # The host needs the verdict before the call returns, so a coroutine would only fault.
        if inspect.iscoroutinefunction(cls.on_check):
            raise TypeError(f"{cls.__name__}.on_check is async; a check answers at once")

    def init(self, config: str) -> None:
        pass

    def on_event(self, event: events.Event) -> None:
        pass

    def on_check(self, check: events.Check) -> events.Verdict:
        return events.Verdict_Allow()

    def on_packet(
        self,
        direction: packets.Direction,
        target: packets.PacketTarget,
        kind: int,
        body: bytes,
    ) -> packets.PacketAction:
        return packets.PacketAction_Pass()

    def on_message(self, message: Message) -> None:
        pass

    def on_request(self, message: Message) -> bytes:
        raise Err("no request handler")

    def on_reply(self, ticket: int, reply: Reply) -> None:
        """An override calls `resolve` first, or awaited tickets never wake."""
        resolve(ticket, reply)

    def on_timer(self, id: int, tag: int) -> None:
        pass

    def on_command(self, call: CommandCall) -> CommandReply:
        return error("This plugin has no command handler.")

    def on_script_call(
        self, name: str, cx: script.ScriptContext, args: script.LuaValues
    ) -> script.LuaValues:
        raise Err("no script handler")

    def on_http(self, request: http.HttpRequest) -> http.HttpReply:
        return http.HttpReply_Response(http.HttpResponse(HTTP_NOT_FOUND, [], b""))

    def on_snapshot(self) -> bytes:
        return b""

    def on_restore(self, state: bytes) -> None:
        pass

    def on_unload(self) -> None:
        pass


def _registers() -> bool:
    """Only the service instance's registrations reach the host; the others skip them."""
    return isinstance(host.context().instance, types.InstanceKind_Service)


def listen(kind: events.EventKind, mode: events.Mode = events.Mode.SYNC) -> None:
    if _registers():
        host.subscribe(kind, mode)


def check(kind: events.CheckKind) -> None:
    if _registers():
        host.subscribe_check(kind)


def command(spec: commands.CommandSpec) -> None:
    if _registers():
        commands.register(spec)


def packet(name: str, direction: packets.Direction) -> None:
    """`name` is the base message's snake-case name, such as `private_chat_notify`."""
    if _registers():
        packets.subscribe(name, direction)


def define(name: str) -> None:
    """Adds `ScriptLib.<name>` for scene Lua, answered by `on_script_call`."""
    if _registers():
        script.define(name)


def plain(status: types.CommandStatus, text: str) -> CommandOutput:
    span = commands.StyledSpan(text, commands.TextStyle.PLAIN)

    return CommandOutput(status, [commands.StyledLine([span])])


def line(text: str) -> CommandReply:
    return commands.CommandReply_Output(plain(types.CommandStatus.SUCCESS, text))


def error(text: str) -> CommandReply:
    return commands.CommandReply_Output(plain(types.CommandStatus.ERROR, text))


def reply_later(call: CommandCall, work) -> CommandReply:
    """Answers pending now and sends the `work()` coroutine's output once it finishes."""

    async def answer() -> None:
        output: CommandOutput
        try:
            output = await work()
        except Exception as failure:
            output = plain(types.CommandStatus.ERROR, str(failure))

        commands.reply(call.id, output)

    spawn(answer())

    return commands.CommandReply_Pending()


__all__ = [
    "Plugin",
    "Ticket",
    "check",
    "command",
    "define",
    "error",
    "later",
    "line",
    "listen",
    "packet",
    "plain",
    "reply_later",
    "resolve",
    "spawn",
]
