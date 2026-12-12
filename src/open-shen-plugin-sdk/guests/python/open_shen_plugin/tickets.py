"""Coroutines stepped by hand from `on_reply`, since an asyncio loop blocks in a WASI poll."""

from collections.abc import Coroutine
from typing import Any

from wit_world.imports import host
from wit_world.imports.replies import Reply

_waiting: dict[int, Coroutine[Any, Any, None]] = {}


class Ticket:
    """Awaits the host's answer to ticket `id`."""

    def __init__(self, id: int) -> None:
        self.id = id

    def __await__(self):
        reply = yield self
        return reply


def _step(task: Coroutine[Any, Any, None], reply: Reply | None) -> None:
    try:
        ticket = task.send(reply)
    except StopIteration:
        return
    except Exception as failure:
        host.log(host.LogLevel.WARN, f"a plugin task failed: {failure!r}")
        return

    _waiting[ticket.id] = task


def spawn(task: Coroutine[Any, Any, None]) -> None:
    """Runs `task` until its first await; replies resume it."""
    _step(task, None)


def resolve(id: int, reply: Reply) -> bool:
    """Resumes the task waiting on ticket `id`; false when none waits."""
    task = _waiting.pop(id, None)
    if task is None:
        return False

    _step(task, reply)

    return True
