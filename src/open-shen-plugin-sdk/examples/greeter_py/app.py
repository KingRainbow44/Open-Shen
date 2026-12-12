"""Welcomes players on login and sends a gift with the async `gift` command."""

from componentize_py_types import Err
from open_shen_plugin import Plugin, command, error, later, listen, plain, reply_later
from wit_world.imports import commands, events, game, host, types
from wit_world.imports.commands import CommandCall, CommandReply

# Mora.
GIFT_ITEM = 202
GIFT_COUNT = 1000


class WitWorld(Plugin):
    def init(self, config: str) -> None:
        listen(events.EventKind.PLAYER_LOGGED_IN)
        to = commands.ArgSpec("to", commands.ArgKind.PLAYER, False)
        command(
            commands.CommandSpec(
                ["gift"], "Sends another player a welcome gift", [to], True
            )
        )

    def on_event(self, event: events.Event) -> None:
        if not isinstance(event, events.Event_PlayerLoggedIn):
            return

        uid = event.value.uid
        try:
            game.send_system_message(uid, "Welcome back.")
        except Err as failure:
            host.log(host.LogLevel.WARN, f"no welcome for {uid}: {failure.value!r}")

    def on_command(self, call: CommandCall) -> CommandReply:
        to = next((arg.value for arg in call.args if arg.name == "to"), None)
        if not isinstance(to, commands.ArgValue_Player):
            return error("Name who gets the gift.")

        # The player may be in another world, so the op can answer through the router later.
        async def gift() -> commands.CommandOutput:
            op = game.AdminOp_GrantItems([types.ItemCount(GIFT_ITEM, GIFT_COUNT)])
            await later.run_op(to.value, op)

            return plain(types.CommandStatus.SUCCESS, f"Sent {to.value} the gift.")

        return reply_later(call, gift)
