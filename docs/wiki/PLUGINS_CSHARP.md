# Plugins in C#

A C# plugin is compiled ahead of time with its .NET runtime into one component by
componentize-dotnet. The guest package `src/open-shen-plugin-sdk/guests/dotnet/` is a set of
sources and one MSBuild file, `OpenShen.Plugins.targets`, that a plugin project imports. The
package holds the namespace `OpenShen.Plugins`: a `Plugin` base class with default exports, events
as records, commands, timers, storage, tasks for the host calls that answer later, and a constant
for every base message.

> [!NOTE]
> Each instance carries its own runtime, about 50 MiB of resident memory. Set
> `instances = "thread"` in `plugin.toml`, as the template `guests/dotnet/plugin.toml` does.

A C# component cannot be pre-initialised with Wizer: the .NET runtime reads the WASI environment
while it starts, and Wizer refuses every import call during initialisation. Each thread's
instance therefore starts the runtime on its first call, which takes about 14 ms in a release
build.

## Requirements

- The .NET 10 SDK on Linux x64.
- Network access on the first build. The build restores componentize-dotnet 0.8.0-preview00011
  and the NativeAOT-LLVM compiler 10.0.0-rc.1.26306.1 from the `dotnet-experimental` feed, and
  downloads wasi-sdk 29 into `~/.wasi-sdk`. `OpenShen.Plugins.targets` pins these versions.

## Writing a plugin

The project file names the plugin class and imports the package:

```xml
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OpenShenPlugin>Demo.DemoPlugin</OpenShenPlugin>
  </PropertyGroup>
  <Import Project="../../guests/dotnet/OpenShen.Plugins.targets" />
</Project>
```

The class derives from `Plugin` and overrides the exports it handles:

- `Init(Init cx, string config)` registers through `cx.Listen`, `cx.Check`, `cx.Command`,
  `cx.Packet` and `cx.Define`. Only the service instance's registrations reach the host; the
  other instances skip them. `cx.IsService` tells the service instance apart.
- `OnEvent(Event e)` receives one record per event, such as `Event.PlayerLoggedIn`. A record with
  a player names it as `Uid`, and every record holds the full payload as `Data`.
- `OnCommand(CommandCall call)` returns `CommandReply.Line`, `CommandReply.Error` or
  `CommandReply.Later`. `call.Caller` is null when the console runs the command. `Later` answers
  as pending and sends the line its task returns. The host fails a pending command after
  8 seconds.
- `OnTimer(ulong id, ulong tag)` runs for each timer that `Host.SetTimer` armed.
- `Game`, `Storage` and `Host` hold the host calls. `AdminOp` builds the operations that
  `Game.RunOp` runs. `Host.PostLocal` hands a message to the plugin's service instance, or to its
  instance for one world, on the same server; `OnMessage` receives it.
- `Later.RunOp`, `Later.Request` and the `Later.Kv*` methods return tasks that complete when the
  answer arrives. They work on the service, world and thread instances; on the service instance,
  `Later.RunOp` runs only on the game. The code after an `await` runs on the instance that
  awaited.
- A host call that fails throws a `WitException` whose `Value` is the WIT error. An exception that
  leaves an export stops the instance and counts as a fault, so catch it where a call may fail.

## Building

```sh
dotnet build -c Release
```

The component is `bin/Release/net10.0/wasi-wasm/native/<project>.wasm`. A first build may stop
with CS2001, a generated file that was not found; build again.

## Example: the C# greeter

The greeter behaves like the [TypeScript greeter](PLUGINS_TYPESCRIPT.md#example-the-typescript-greeter).
Its source is `src/open-shen-plugin-sdk/examples/greeter_cs/`, and a built copy is
`src/open-shen-plugin-sdk/fixtures/greeter_cs.wasm`.

## Example: the demo

The demo gives 160 Primogems on every login, answers `hello-world`, and mails every player online
once an hour. Its source is `src/open-shen-plugin-sdk/examples/csharp_demo/`, with its
`plugin.toml`, and a built copy is `src/open-shen-plugin-sdk/fixtures/csharp_demo.wasm`.

1. Create `plugins/demo/`. Copy `csharp_demo.wasm` into it as `plugin.wasm`, and copy the
   example's `plugin.toml` beside it.
2. Enable and grant the plugin, and give every new account the permission for its command:

   ```toml
   [plugins]
   enabled = ["demo"]

   [plugins.demo]
   grants = "event.game.player.logged_in,event.game.player.leaving,command.register,game.write.grant_items,game.write.send_mail,admin.op"

   [sdk]
   default_permissions = ["plugin.demo.hello_world"]
   ```

   `default_permissions` reaches only accounts created after the change. Grant
   `plugin.demo.hello_world` to existing accounts as described in
   [ADMINISTRATION.md](ADMINISTRATION.md#permissions).
3. Start the server and log in. 160 Primogems arrive at once.
4. Send `hello-world` to the server contact; it answers "Hello, player!". The same command from
   the console answers "Hello, console!".
5. An hour after the server starts, and every hour after, each player online on that game server
   receives the mail "Hourly check-in".

How it works:

- `Init` subscribes to `PlayerLoggedIn` on the world's thread and to `PlayerLeaving` on the
  service instance, and registers `hello-world`. On the service instance it also arms the hourly
  timer, so the server has one timer.
- On a login, the world's instance grants the Primogems through `Game.RunOp` with
  `AdminOp.GrantItems`, and tells the service instance the uid through `Host.PostLocal`. The
  service instance counts the worlds each player is in, and forgets a player whose count drops
  to zero on `PlayerLeaving`. A co-op visit raises both events, in either order, so a count stays
  right where a set would lose the player.
- `OnTimer` queues every player online and mails them with `AdminOp.SendMail`, 50 per call and the
  rest a second later, so a full server stays under the 64 changes one call may make and the
  200 messages a second of a plugin. The service instance has no world, so each mail needs
  `admin.op` and goes through the admin router to the player's game.
- Every host call sits in a `try`, so an op that fails, such as a grant to a player whose bag is
  full, is logged and never stops the instance.
- A login on a co-op visit counts as a login, so it grants the Primogems again.
