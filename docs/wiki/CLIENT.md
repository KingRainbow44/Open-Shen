# Patching the Client

A patched 7.2 client logs in to an Open Shen server instead of the official one. This page covers
installing the patch, pointing it at a server, using a server's own keys, and what to do before an
official update.

## What you need

- The 7.2 client, installed.
- The Open Shen patch: `openshen-windows-x86_64.zip` from the Open Shen release page. It contains
  `openshen.dll` and `config.example.toml`. Contributors who build the patch from source should
  see "Connecting the 7.2 client" in [DEV_SETUP.md](DEV_SETUP.md).

## Installing the patch

The installation uses two folders: the folder that holds the game executable, and the client's
Unity data folder beside it. The Unity data folder's name ends in `_Data`.

1. In the Unity data folder, open `Plugins/` and locate `Astrolabe.dll`.
2. Move that `Astrolabe.dll` out of `Plugins/` into the folder that holds the game executable, and
   rename it to `AstrolabeOrig.dll`. The name must be exact.
3. Copy `openshen.dll` from the patch into `Plugins/`, and rename it to `Astrolabe.dll`.
4. Copy `config.example.toml` from the patch into the folder that holds the game executable, and
   rename it to `config.toml`.

The result is the following layout:

```
<game folder>/
    AstrolabeOrig.dll       the client's original
    config.toml             the patch's settings
    <Unity data folder>/
        Plugins/
            Astrolabe.dll   the patch, renamed from openshen.dll
```

## Pointing it at your server

`config.toml` sets the location of the server. Every key is optional, and the defaults reach a
server on the same computer. For the [QUICK_START.md](QUICK_START.md) setup, the file can stay
unchanged.

| Key | Default | Description |
|---|---|---|
| `address` | `"localhost"` | The server's domain, IP or host name |
| `port` | `8080` | The server's HTTP port |
| `https` | `false` | `true` when the server is behind a proxy that serves TLS |

For a server on your local network, set `address` to the host's IP:

```toml
address = "192.168.1.20"
```

For a public server, use the values its administrator provides. These are often a domain with
`port = 443` and `https = true`.

The file holds four more keys:

- `console`: `"shown"` opens a console window beside the game with the patch's log. The default
  is `"hidden"`.
- `require_fetched_keys`: see the next section.
- `redirected_domains`: the domains the patch redirects to your server. Leave it unchanged unless
  you know it needs to change.
- `chainload`: DLLs the patch loads once its own hooks are in, such as client mods. Paths are
  relative to the game folder, or absolute; they load in order and each one is logged to
  `open-shen-patch.log`. The default is an empty list.

  ```toml
  chainload = ["mods/gm_overlay.dll"]
  ```

Two launch options take precedence over the file: `--ps-addr <host>` sets the address and
`--ps-port <port>` sets the port. Use them to switch between servers without editing
`config.toml`. Add them to a shortcut's Target field after the executable path, or to your
launcher's launch options field.

> [!IMPORTANT]
> If `config.toml` contains an error, the patch ignores the whole file and uses the defaults. It
> writes the error to `open-shen-patch.log` next to the game executable. The log is cleared each
> time the game starts, and it is the first place to look when the client does not connect. Under
> Proton or Wine, the log is beside the executable inside the prefix.

## Servers with their own keys

A server may use its own private keys instead of the community set. The same patch works: each
time the game starts, it fetches the server's public keys.

> [!WARNING]
> If that fetch fails, the patch falls back to its built-in keys. Their private halves are public.
> Set `require_fetched_keys = true` to stop instead: the game then shows a message box with the
> error and exits, rather than continuing with the built-in keys.

## Before an official update

Remove the patch before updating the client to a new official version:

1. Move the patch's `Astrolabe.dll` out of `Plugins/`. Keep it for later, or delete it.
2. Move `AstrolabeOrig.dll` back into `Plugins/`, and rename it to `Astrolabe.dll`.

Once the update is complete, install the patch again, starting from the top of this page.
