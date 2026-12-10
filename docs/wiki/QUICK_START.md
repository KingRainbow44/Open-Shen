# Quick Start

This page is for individual users only. For server administrators, see
[Admin Quick Start](ADMIN_QUICK_START.md) instead.

> [!NOTE]
> With this setup, multiplayer is possible over the local network, with port forwarding, or with
> UDP reverse proxies.

## Requirements

- A 64-bit (x86-64) Windows or Linux computer. Releases ship x86-64 builds only.
- The 7.2 game client.
- Disk space for the resource pack, which holds the game data the server reads.

The client and its patch run on Windows only. On a Linux host, run the client under Wine or
Proton, or run it on a Windows computer on the same network and follow
[Letting friends on your network join](#letting-friends-on-your-network-join).

## 1. Download the server

Download the archive for your system from the Open Shen release page:

| System | Archive |
|---|---|
| Linux | `open-shen-linux-x86_64.tar.gz` |
| Windows | `open-shen-windows-x86_64.zip` |

The archive unpacks to one folder which holds:

- the `open-shen` binary (`open-shen.exe` on Windows), which is the server;
- `resources/open-shen.example.toml`, the example configuration;
- `resources/keys/`, the keys the stock client patch expects.

On Linux, unpack the archive and enter the folder:

```sh
tar -xzf open-shen-linux-x86_64.tar.gz
cd open-shen-linux-x86_64
```

On Windows, right-click the zip and select **Extract All**. This creates a folder that holds a
second folder of the same name. Open the inner folder, which contains `open-shen.exe`. To open
PowerShell there, click the Explorer address bar, type `powershell` and press Enter. Run the
commands below in that window.

The executable is not signed, so SmartScreen may block it on first launch. Select **More info**,
then **Run anyway**.

> [!IMPORTANT]
> Always start the server from inside this folder. The server resolves `resources/keys/`, its
> configuration and its data relative to the folder it is started from.

## 2. Download the resource pack

Download the 7.2.0 pack from the `Open-Shen-Resources` releases. The server reads the `.zip`
directly; it does not need to be unpacked.

Store the pack inside the server folder, or in another location you can reference later.

## 3. Create the configuration

Copy the example configuration to `open-shen.toml` in the server folder:

```sh
cp resources/open-shen.example.toml open-shen.toml
```

On Windows, in PowerShell:

```powershell
Copy-Item resources\open-shen.example.toml open-shen.toml
```

Open `open-shen.toml` in a text editor and find the `[resources]` section. Set `path` to the pack:
either the `.zip` file, or, if it was unpacked, the folder that holds `pack.toml`.

```toml
[resources]
path = "7.2.0.zip"
```

Use the file name that was downloaded. A relative path is resolved from the folder the server is
started in.

> [!WARNING]
> On Windows, write the path with forward slashes (`C:/Games/OpenShen/7.2.0.zip`) or in single
> quotes. TOML reads a backslash inside double quotes as an escape.

No other setting needs to change for local play. Every section in the example file carries a
comment, and [CONFIGURATION.md](CONFIGURATION.md) describes the rest.

## 4. Start the server

From the server folder, run:

```sh
./open-shen
```

On Windows, run `.\open-shen.exe`.

The server loads the pack first, which takes some time. Logins are refused until the log shows
this line:

```
game serving tunnels at ...
```

The server is then ready. If the system firewall asks whether to allow `open-shen` to accept
connections, allow it.

## 5. Patch the client

The client needs a patch to connect to your server instead of the official one. Download
`openshen-windows-x86_64.zip` from the same Open Shen release page, then follow
[CLIENT.md](CLIENT.md).

The patch defaults to a server on the same computer. If the game and the server run on one
machine, its configuration needs no changes.

## 6. Log in

Start the game and log in with any name and password.

The example configuration sets `auto_create = true` in `[sdk]`, so an unknown name becomes a new
account with the password entered. Log in with the same name and password to return to that
account.

## Letting friends on your network join

By default, the server tells clients to connect to `127.0.0.1`, which only works on the host
computer. To allow other computers on your network to connect:

1. Find the host computer's local IP address, for example `192.168.1.20`. On Windows, run
   `ipconfig` and read the IPv4 Address line. On Linux, run `ip -4 addr`.
2. In `open-shen.toml`, set `advertise_host` in `[gate]` to that IP, and `gate_address` in
   `[sdk]` to the same IP with port 22102:

   ```toml
   [sdk]
   gate_address = "192.168.1.20:22102"

   [gate]
   advertise_host = "192.168.1.20"
   ```

   Both values must be IP addresses, not host names.
3. Restart the server.
4. Allow these two ports through the host computer's firewall:

   | Port | Protocol | Used by |
   |---|---|---|
   | 8080 | TCP | Logins and the region list |
   | 22102 | UDP | The game connection |

   On Windows, in a PowerShell window opened as administrator:

   ```powershell
   New-NetFirewallRule -DisplayName "Open Shen UDP" -Direction Inbound -Protocol UDP `
       -LocalPort 22102 -Action Allow
   New-NetFirewallRule -DisplayName "Open Shen TCP" -Direction Inbound -Protocol TCP `
       -LocalPort 8080 -Action Allow
   ```

   On Linux with ufw:

   ```sh
   sudo ufw allow 8080/tcp
   sudo ufw allow 22102/udp
   ```

5. Each player patches their client as described in [CLIENT.md](CLIENT.md) and sets `address` in
   their `config.toml` to the host's IP.

> [!WARNING]
> Port 22102 is UDP. A firewall rule or port forward that covers TCP only lets the client through
> the login screens, after which the game connection fails.

Players outside your network need your public IP in these settings instead, and both ports must be
forwarded on your router. This makes the server public, so read
[Before opening the server to the public](#before-opening-the-server-to-the-public) first.

Once the server advertises a public IP, a client on the host computer may fail to connect unless
the router supports NAT loopback (also called hairpinning).

## Before opening the server to the public

`auto_create` allows anyone who can reach port 8080 to create an account. Disable it on any server
reachable from outside your network, and create each account with the admin CLI instead:

1. In `open-shen.toml`, set `auto_create = false` in `[sdk]`.
2. Find the commented-out `[admin]` block further down and uncomment it:

   ```toml
   [admin]
   listen = "127.0.0.1:22400"
   [[admin.tokens]]
   name = "ops"
   token_env = "OPEN_SHEN_ADMIN_TOKEN"
   permissions = "*"
   ```

   Keep `listen` on `127.0.0.1`. Any other address also requires `[admin.tls] dir`; without it,
   the server exits with code 2.
3. Generate a token of at least 32 bytes. `openssl rand -base64 24` prints one. A shorter token
   stops the server at startup.
4. Set `OPEN_SHEN_ADMIN_TOKEN` to that token in the shell the server is started from, then start
   the server:

   ```sh
   export OPEN_SHEN_ADMIN_TOKEN='<your token>'
   ./open-shen
   ```

   In PowerShell, use `$env:OPEN_SHEN_ADMIN_TOKEN = '<your token>'`.
5. Obtain `open-shen-cli`. The release archives do not include it, and the server console has no
   account command, so build it from a source checkout ([DEV_SETUP.md](DEV_SETUP.md)). This is the
   only option on a Windows host:

   ```sh
   cargo build --release -p open-shen-cli
   ```

   The binary is written to `target/release/`. See "The admin CLI" in
   [ADMINISTRATION.md](ADMINISTRATION.md) for details.
6. In a second shell, set the same `OPEN_SHEN_ADMIN_TOKEN`, then create an account. The CLI reads
   the password as one line from stdin, never from an argument:

   ```sh
   printf '%s\n' 'a long password' | open-shen-cli account create alice
   ```

   In PowerShell:

   ```powershell
   'a long password' | .\open-shen-cli.exe account create alice
   ```

   Add `--permissions '*'` to your own account to make it an administrator.

With the admin server on `127.0.0.1:22400`, the CLI defaults reach it without further flags. See
"Accounts" and "Permissions" in [ADMINISTRATION.md](ADMINISTRATION.md) for the remaining commands.

## Stopping the server

Press Ctrl+C in the server window. The server saves every player before it exits, so wait for it
to finish instead of closing the window. A Ctrl+C at the console prompt first clears any command
typed there; press it again on the empty prompt to stop the server. Without the line editor, the
console reads plain lines and Ctrl+C stops the server at once.

On Windows, Ctrl+Break also stops the server.

> [!WARNING]
> Closing the console window starts the same shutdown, but Windows ends the process about 5
> seconds later, so the saves may not finish. Use Ctrl+C or Ctrl+Break instead, or one of the
> methods below when a program hosts the server.

A program that hosts the server on Windows stops it as follows:

- **Pseudoconsole (ConPTY).** The host is not attached to the server's console and cannot send it
  a console event. It writes `\x03` (Ctrl+C) to the pseudoconsole's input pipe, twice if a
  command may be typed at the prompt, since the first one clears the command. Closing the
  pseudoconsole also stops the server, under the same 5-second limit as closing a window.
- **Shared console.** The host starts the server with `CREATE_NEW_PROCESS_GROUP` and calls
  `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, <server process id>)`. It never passes 0 as the
  process group, which signals every process on the console, the host included. Under this flag,
  Windows ignores Ctrl+C events for the server, so Ctrl+C stops it only at the line editor prompt.

Do not start the server with `start /b`. The server then shares the input of `cmd.exe`, and the
two compete for every key pressed.

## Data location

The server stores its SQLite databases in `data/`, inside the folder it is started from. The
folder is created on first start and holds two files:

- `data/accounts.db`: accounts and passwords.
- `data/region-dev.db`: all player game data.

> [!WARNING]
> Stop the server before backing up these files. A copy taken while the server runs may be
> corrupt.

Starting the server from a different folder creates a new, empty `data/` there, and existing
players appear to be missing. Their data remains in the original folder.

## Updating

1. Stop the server with Ctrl+C.
2. Download the new archive and unpack it.
3. Copy the new `open-shen` binary and `resources/` folder over the old ones. Keep your
   `open-shen.toml`, your pack and your `data/` folder.
4. Compare your `open-shen.toml` with the new `resources/open-shen.example.toml` and copy across
   any new sections you need.
5. If the release requires a newer pack, download it and point `[resources] path` at it.
6. Start the server again, and update the client patch the same way it was installed
   ([CLIENT.md](CLIENT.md)).

For problems, see [TROUBLESHOOTING.md](TROUBLESHOOTING.md).
