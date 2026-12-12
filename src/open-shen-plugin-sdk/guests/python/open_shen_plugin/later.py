"""Awaitable versions of the host calls that answer through `on_reply`."""

from componentize_py_types import Err
from wit_world.imports import game, messages, replies, storage, types

from .tickets import Ticket


class ReplyError(Exception):
    """A failed answer, its WIT error as `payload`."""

    def __init__(self, payload: types.HostError | game.OpError) -> None:
        super().__init__(payload)
        self.payload = payload


def _unwrap(answer):
    if isinstance(answer, Err):
        raise ReplyError(answer.value)

    return answer.value


def _unexpected(call: str, reply: replies.Reply) -> ReplyError:
    text = f"{call} was answered with {type(reply).__name__}"

    return ReplyError(types.HostError_Unavailable(text))


async def run_op(uid: int, op: game.AdminOp) -> list[str]:
    """Runs `op` on `uid`, waiting on the router when the player is in another world."""
    outcome = game.run_op(uid, op)
    if isinstance(outcome, game.OpOutcome_Done):
        return outcome.value

    reply = await Ticket(outcome.value)
    if not isinstance(reply, replies.Reply_Op):
        raise _unexpected("run-op", reply)

    return _unwrap(reply.value)


async def request(
    to_plugin: str,
    target: messages.Target,
    channel: str,
    payload: bytes,
    timeout_ms: int,
) -> bytes:
    """Waits for `to_plugin`'s `on_request` answer; a `timeout_ms` of 0 waits 5 s, 30 s at most."""
    id = messages.request(to_plugin, target, channel, payload, timeout_ms)
    reply = await Ticket(id)
    if not isinstance(reply, replies.Reply_Message):
        raise _unexpected("a request", reply)

    return _unwrap(reply.value)


async def kv_get(key: str) -> storage.KvEntry | None:
    reply = await Ticket(storage.kv_get(key))
    if not isinstance(reply, replies.Reply_Value):
        raise _unexpected("kv-get", reply)

    return _unwrap(reply.value)


async def kv_list(prefix: str) -> list[storage.KvEntry]:
    """Every row whose key starts with `prefix`, in key order."""
    reply = await Ticket(storage.kv_list(prefix))
    if not isinstance(reply, replies.Reply_Entries):
        raise _unexpected("kv-list", reply)

    return _unwrap(reply.value)


async def _written(call: str, id: int) -> bool:
    reply = await Ticket(id)
    if not isinstance(reply, replies.Reply_Written):
        raise _unexpected(call, reply)

    return _unwrap(reply.value)


async def kv_put(key: str, value: bytes) -> None:
    """Fails when racing writers kept beating the put to the row."""
    if not await _written("kv-put", storage.kv_put(key, value)):
        raise ReplyError(types.HostError_Failed("kv-put lost to racing writers"))


async def kv_delete(key: str) -> None:
    await _written("kv-delete", storage.kv_delete(key))


async def kv_cas(key: str, expected: int | None, value: bytes | None) -> bool:
    """Writes only while the row is at `expected` (None: absent); false when another write won."""
    return await _written("kv-cas", storage.kv_cas(key, expected, value))
