# Plugins in Python

A Python plugin is bundled with the CPython interpreter into one component by `componentize-py`.
The guest package `src/open-shen-plugin-sdk/guests/python/open_shen_plugin/` holds a `Plugin` base
class with default exports, helpers that register only on the service instance, awaitables for the
host calls that answer later, and a constant for every base message.

> [!NOTE]
> Each instance carries its own interpreter, about 8 MiB of memory. Set `instances = "thread"` in
> `plugin.toml`, as the template `guests/python/plugin.toml` does.

## Requirements

- uv, which runs `componentize-py`.
- `componentize-py` 0.25.0. Version 0.26.0 stops with "duplicate items detected" on the plugin
  WIT. `tools/plugin-fixtures.sh` pins 0.25.0.

## Writing a plugin

The plugin is a module, `app.py`, that defines `WitWorld` as a subclass of `Plugin`:

```python
from open_shen_plugin import Plugin, listen
from wit_world.imports import events, game


class WitWorld(Plugin):
    def init(self, config: str) -> None:
        listen(events.EventKind.PLAYER_LOGGED_IN)

    def on_event(self, event: events.Event) -> None:
        if isinstance(event, events.Event_PlayerLoggedIn):
            game.send_system_message(event.value.uid, "Welcome back.")
```

- Variants are dataclasses named after the variant and the case, such as
  `events.Event_PlayerLoggedIn`, and their payload is `value`.
- A host call that fails raises `componentize_py_types.Err`, whose `value` is the WIT error.
- The coroutines of `later` (`run_op`, `request` and the `kv_*` functions) wait on a ticket.
  `Plugin.on_reply` resumes them; an override calls `resolve` first.
- `run_op`, `request` and the `kv_*` functions work on the service, world and thread instances;
  on the service instance, `run_op` runs only on the game. The code after an `await` runs on the
  instance that awaited.
- A check answers at once, so an `async def on_check` fails the build with a `TypeError`.
- `reply_later(call, work)` answers a command as pending, runs the coroutine `work`, and sends its
  output through `commands.reply`. The host fails a pending command after 8 seconds.
- The package runs coroutines itself, because an `asyncio` loop blocks the instance in a WASI
  poll. Only the awaitables of `later` may be awaited.

## Building

```sh
uvx componentize-py@0.25.0 -d ../../wit -w plugin componentize app \
    -p . -p ../../guests/python -o plugin.wasm
```

## Example: the Python greeter

The greeter behaves like the [TypeScript greeter](PLUGINS_TYPESCRIPT.md#example-the-typescript-greeter).
Its source is `src/open-shen-plugin-sdk/examples/greeter_py/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/greeter_py.wasm`.
