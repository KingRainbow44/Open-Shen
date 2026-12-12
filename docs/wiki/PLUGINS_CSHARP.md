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
  other instances skip them.
- `OnEvent(Event e)` receives one record per event, such as `Event.PlayerLoggedIn`. A record with
  a player names it as `Uid`, and every record holds the full payload as `Data`.
- `OnCommand(CommandCall call)` returns `CommandReply.Line`, `CommandReply.Error` or
  `CommandReply.Later`. `call.Caller` is null when the console runs the command. `Later` answers
  as pending and sends the line its task returns. The host fails a pending command after
  8 seconds.
- `OnTimer(ulong id, ulong tag)` runs for each timer that `Host.SetTimer` armed.
- `Game`, `Storage` and `Host` hold the host calls. `AdminOp` builds the operations that
  `Game.RunOp` runs.
- `Later.RunOp`, `Later.Request` and the `Later.Kv*` methods return tasks that complete when the
  answer arrives. `Later.Request` and the `Later.Kv*` methods work on the service, world and
  thread instances, `Later.RunOp` on world and thread instances. The code after an `await` runs
  on the instance that awaited. A host call that fails throws a `WitException` whose `Value` is the WIT error.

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
2. Enable and grant the plugin:

   ```toml
   [plugins]
   enabled = ["demo"]

   [plugins.demo]
   grants = "event.game.player.logged_in,command.register,game.read,game.write.grant_items,game.write.send_mail"
   ```

3. Grant `plugin.demo.hello_world` to the accounts that may run the command.
4. Start the server and log in. 160 Primogems arrive at once.
5. Send `hello-world` to the server contact; it answers "Hello, player!". The same command from
   the console answers "Hello, console!".
6. An hour after the first login in a world, every player in that world receives the mail
   "Hourly check-in", and again every hour after.

How it works:

- `Init` subscribes to `PlayerLoggedIn` and registers `hello-world`.
- `OnEvent` grants the Primogems through `Game.RunOp` with `AdminOp.GrantItems`, then arms the
  hourly timer.
- A thread instance serves every world on its thread, so the demo cannot remember in a field
  whether a world has its timer. It keeps a `mail-armed` row in world-local storage with
  `Storage.WorldSet`, and arms the timer only while `Storage.WorldGet` finds none. Each world
  therefore has one timer.
- `OnTimer` sends the mail to each player of `Game.PlayersInWorld()` with `AdminOp.SendMail`. Mail
  belongs to the multi server, so each send is routed there.
