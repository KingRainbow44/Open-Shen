# Plugins in TypeScript

A TypeScript plugin is bundled with its JavaScript engine into one component by `jco
componentize`. The guest package `src/open-shen-plugin-sdk/guests/javascript/` holds the types
generated from the plugin WIT, default exports, helpers that register only on the service instance,
promises for the host calls that answer later, and a constant for every base message.

> [!NOTE]
> Each instance carries its own engine, about 3 MiB of memory. Set `instances = "thread"` in
> `plugin.toml`, as the template `guests/javascript/plugin.toml` does, so that one instance per
> worker thread serves every world.

## Requirements

- Bun, which runs `jco` and installs the guest package.
- `@bytecodealliance/jco` 1.43.0. `tools/plugin-fixtures.sh` pins this version.
- TypeScript as a development dependency, and a `tsconfig.json` that includes `plugin.ts`, as the
  greeter's do, for the type check.

## Writing a plugin

The plugin is one module, `plugin.ts`, that re-exports the defaults and overrides the exports it
handles:

```ts
import { command, later, listen, plain, runOp } from "@open-shen/plugin";
import type { PluginExports } from "@open-shen/plugin/exports";
import type { CommandCall, CommandReply } from "open-shen:plugin/commands@0.1.0";
import type { Event } from "open-shen:plugin/events@0.1.0";
import { sendSystemMessage } from "open-shen:plugin/game@0.1.0";

export * from "@open-shen/plugin/exports";

export type Checked = PluginExports<typeof import("./plugin")>;

export function init(_config: string): void {
    listen("player-logged-in", "sync");
}

export function onEvent(event: Event): void {
    if (event.tag === "player-logged-in") {
        sendSystemMessage(event.val.uid, "Welcome back.");
    }
}
```

- Variants are objects with a `tag` and a `val`, enums are strings, and `u64` values are
  `bigint`.
- `Checked` holds the plugin's exports to the types of the plugin WIT, so `tsc` refuses an
  `onCheck` that is `async`: the host needs the verdict before the call returns. The bundler
  turns `async` functions into plain ones, so nothing at run time can tell.
- A host call that fails throws an `Error` whose `payload` is the WIT error.
- `runOp`, `request` and the `kv*` functions of the package return promises. The package's
  `onReply` resolves them. A plugin that exports its own `onReply` calls `resolve` first.
- `runOp`, `request` and the `kv*` functions work on the service, world and thread instances; on
  the service instance, `runOp` runs only on the game. The code after an `await` runs on the
  instance that awaited.
- `later(call, work)` answers a command as pending, then sends the output of `work` through
  `commands.reply`. The host fails a pending command after 8 seconds.
- `packets` holds one constant per base message, such as `packets.PrivateChatNotify`, with the
  name that `packet` subscribes by and its kind.

## Building

```sh
bun install
bunx tsc --noEmit
bunx @bytecodealliance/jco@1.43.0 componentize plugin.ts \
    --wit ../../wit --world-name plugin -o plugin.wasm
```

`tsc` is the step that refuses a plugin whose exports do not match the WIT; `jco` does not check
types.

The bundler reports each `open-shen:plugin/...` import as unresolved; `jco` links those imports to
the host, so the warning is expected.

## Example: the TypeScript greeter

The greeter welcomes each player on login and sends another player 1000 Mora with `gift`, which
awaits the grant before it answers. When it is also granted `event.game.monster.died`, it counts
each player's monster kills per world in `world-local` rows and reports them with `kills`. Its source is `src/open-shen-plugin-sdk/examples/greeter_ts/`,
and a built copy is `src/open-shen-plugin-sdk/fixtures/greeter_ts.wasm`. It needs the capabilities
`event.game.player.logged_in`, `command.register`, `game.write.system_message` and
`game.write.grant_items`, with `admin.op` optional as for the item gift in
[PLUGINS.md](PLUGINS.md#example-the-item-gift).
