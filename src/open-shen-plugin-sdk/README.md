# Open Shen plugin SDK

The WIT package `open-shen:plugin` and the Rust guest crate for Open Shen server plugins.

A server plugin is one WebAssembly component, `plugin.wasm`, beside its manifest, `plugin.toml`.
The server loads it into the roles its manifest names and runs it in a sandbox, with only the
capabilities the operator grants. [PLUGINS.md](../../docs/wiki/PLUGINS.md) covers configuration,
capabilities and the host API in full.

## Requirements

- A Rust toolchain recent enough for edition 2024, with the `wasm32-wasip2` target:

  ```sh
  rustup target add wasm32-wasip2
  ```

- A checkout of Open Shen, for the path of this crate.

## A first plugin

The plugin below sends each player a chat line on login. `Cargo.toml`:

```toml
[package]
name = "welcome"
version = "0.1.0"
edition = "2024"
license = "AGPL-3.0-only"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
open-shen-plugin-sdk = { path = "../open-shen/src/open-shen-plugin-sdk" }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

The `path` points at this folder in the checkout. `src/lib.rs`:

```rust
use open_shen_plugin_sdk::prelude::*;

struct Welcome;

impl Plugin for Welcome {
    fn init(cx: &Init) -> Result<(), String> {
        cx.listen(EventKind::PlayerLoggedIn, Mode::Sync)?;
        Ok(())
    }

    fn on_event(event: Event) {
        if let Event::PlayerLoggedIn(login) = event
            && let Err(error) = game::send_system_message(login.uid, "Welcome back.")
        {
            host::log(LogLevel::Warn, &format!("no welcome for {}: {error:?}", login.uid));
        }
    }
}

export_plugin!(Welcome);
```

`init` registers what the plugin listens to. Each event needs its capability granted, or `listen`
fails and the plugin does not load. Every other export keeps the SDK's default answer.

`plugin.toml`:

```toml
id = "welcome"
name = "Welcome"
version = "0.1.0"
api = "0.1"
services = ["game"]
description = "Welcomes each player on login."
requires = ["event.game.player.logged_in", "game.write.system_message"]
```

## Building

```sh
cargo build --release --target wasm32-wasip2
```

The component is `target/wasm32-wasip2/release/welcome.wasm`.

## Installing

1. Create `welcome/` in the server's `[plugins] dir` (`plugins/` by default).
2. Copy `welcome.wasm` into it as `plugin.wasm`, and `plugin.toml` beside it.
3. Start the server. On a terminal, it asks whether to enable the plugin and grant its required
   capabilities, then writes the answers into its config file.

Without a terminal, list the plugin and its grants in the config file instead:

```toml
[plugins]
enabled = ["welcome"]

[plugins.welcome]
grants = "event.game.player.logged_in,game.write.system_message"
```

Filesystem, network and environment access are never asked for. The operator grants them in
`[plugins.<id>.sandbox]`; see [PLUGINS.md](../../docs/wiki/PLUGINS.md#sandbox).

## Developing

After each build, copy the new `plugin.wasm` over the old one and reload the plugin from the
server console:

```
plugin reload welcome
```

The new build replaces the old one without a restart, and `plugin list` shows its state and fault
count. `open-shen-cli plugins reload welcome` reloads it on every server of the region.

## Further reading

- [PLUGINS.md](../../docs/wiki/PLUGINS.md): the operator's guide and the Rust walkthroughs.
- [TypeScript](../../docs/wiki/PLUGINS_TYPESCRIPT.md), [Python](../../docs/wiki/PLUGINS_PYTHON.md),
  [C#](../../docs/wiki/PLUGINS_CSHARP.md) and [C](../../docs/wiki/PLUGINS_C.md): plugins in other
  languages.
- [examples/README.md](examples/README.md): every example plugin.
