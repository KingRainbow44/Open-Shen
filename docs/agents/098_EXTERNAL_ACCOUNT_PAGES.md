# Human - Account pages in the system browser

Build a per-server option that makes the game open its account pages (register, forgot password) in the player's system browser instead of the in-game browser. Kobe decided this after we proved Cloudflare Turnstile can't pass in the game's embedded browser (CEF/Chromium 100 under Wine, error 600010, "bot behavior detected"; Cloudflare lists old and embedded browsers as limited support). Not every server needs it (a server without Turnstile, or with a page that works in-game, keeps the in-game browser), so it is opt-in per server.

**What exists (read first):**
- open-shen repo `/home/kobed/Projects/open-shen`: sdk serves `/server.json` (`src/open-shen-sdk/src/http/mod.rs`, `http/patch.rs`, `config.rs`; documented in `docs/wiki/CONFIGURATION.md` and `DEPLOYING.md`). The register/forgot-password links the client opens hit sdk `/login-platform/index.html` (`src/open-shen-sdk/src/http/register/mod.rs`), which redirects to `<frontend_url>/register` (fragment kept).
- client mod `src/open-shen-client` (submodule; private repo `Open-Shen/client`): reads `--server`'s `/server.json` (`keys.rs` `parse_server_json`, `win/fetch.rs`); hooks ZenFulcrum `Browser.LoadURL` (`scan/sites.rs` `Site::BrowserLoadUrl`, detour in `win/http.rs`) and already rewrites `https://account.hoyoverse.com/login-platform/index.html -> https://sdk.<server>/login-platform/index.html`; has a `ShellExecuteW` detour (`win/shell.rs`) that already opens the third-party login page in the system browser. Read the client's `src/INDEX.md`.
- Evidence of the flow on the human's client: `/mnt/shared/GameLibrary/Genshin Impact/open-shen-patch.log` (read-only) shows `BrowserLoadUrl: ... -> https://sdk.openshen.net/login-platform/index.html` for register (05:11-05:17Z) and forgot password.

**Design (write it down first, short, in `docs/agents/` of open-shen, numbered next free, per `docs/agents/README.md`):**
- sdk: a config option (e.g. `[sdk] external_account_pages = true`, default false) published in `server.json` as an optional field (name it in the same style as the existing fields; older clients must ignore it, newer clients treat a missing field as false). `website-deploy.yml` sets it on (the demo uses Turnstile).
- client: when `server.json` says so, the `Browser.LoadURL` detour, for URLs it rewrote to the sdk's `/login-platform/` path (register, forgot password, any other account page the game opens there; list which actions you found), opens the rewritten URL in the system browser via the same mechanism `win/shell.rs` uses, and keeps the in-game webview from loading it. Decide what the webview shows instead: close it if the game tolerates that, else load a tiny `data:` page saying "Continue in your browser"; prefer what the game handles cleanly. Third-party (social) login keeps its existing behaviour.
- Decide whether to key on a URL path list or on the game's action; justify in one line.
- Name what an old client does with the new field (ignores it, keeps in-game behaviour) and what a new client does with an old sdk (field missing, in-game).

**Tests:** sdk: server.json includes the field only when set (golden/JSON test), config parse. client: `parse_server_json` reads the flag (missing = false), the decision function (URL + flag -> external or in-game) for register, forgot password, a non-account URL and the social login URL. In-game: NEVER launch or touch the human's running game (from `/mnt/shared/GameLibrary`). Only if `~/.claude/skills/genshin-impact/scripts/game.sh status` shows no test client, you may use the test copy via `[local test launcher]` against the local dev server with the flag on, press "Register now", and confirm from the patch log that the system browser was asked to open the sdk URL (a browser window opening on Kobe's desktop is acceptable for one check; close it). Otherwise record unticked `**In-game:**` checks in `docs/CATALOGUE.md` (sorted, your lines only).

**Branches:** open-shen `feat/sdk-external-account-pages` (worktree under `/home/kobed/Projects/open-shen-wt/`, from main 5312e6be7; init submodules, fetching the client's recorded commit from `/home/kobed/Projects/open-shen/src/open-shen-client` if the remote lacks it); client repo branch `feat/external-account-pages` in its own worktree of the submodule repo. Don't bump the submodule pointer in open-shen; I do that at merge.

Rules: all cargo through `bq run` (build-queue skill; check how the client crate builds for Windows); never clippy; gate = fmt + touched crates' tests. No `rm` (python shutil), no docker. Signed commits (`git commit -S -F <msgfile>`), subjects per each repo's history and `.claude/rules/commits.md`; if the commit hook denies for a trailer, add exactly the line it names. Never push. Comments per `.claude/rules/comments.md`, never name reference projects or the official server's code. Docs: CONFIGURATION (the option), DEPLOYING (website layout turns it on), client docs. Don't end your turn while a build or test runs.

Report: design decisions, commits per repo, tests, in-game result or not run.

---

# Agent - Design

## sdk

- `[sdk] external_account_pages: bool`, `#[serde(default)]`, so false when absent
  (`OPEN_SHEN__SDK__EXTERNAL_ACCOUNT_PAGES` in compose).
- `/server.json` gains `"externalAccountPages": true`, camelCase like `sdkServer` and
  `dispatchKey`, serialised only when the option is on (`skip_serializing_if`). An sdk with the
  option off leaves the field out.
- `server_json_body` takes the flag next to the URLs and keys.
- `resources/compose/website-deploy.yml` sets it on: the website's register page carries Turnstile.

## Client

- `parse_server_json` returns a `ServerJson { origins, keys, account_pages }` struct instead of
  the tuple. `account_pages: AccountPages` is `InGame` (default, field missing or false) or
  `SystemBrowser` (field true). Kept beside `Origins` in `config.rs`.
- `win/mod.rs` stores it in a `OnceLock` set before `ORIGINS`, so a hook that waited on the
  origins sees it. Without `--server` (config file, or the offline edition
  started without it) it stays unset, `InGame`; `--server` wins over offline.
- `redirect::opens_in_system_browser(url, origins, account_pages)`: true only for
  `SystemBrowser` and a URL on the SDK origin whose path starts with `/login-platform/`. The
  detour asks it about the URL it is about to load, rewritten or already on the origin.
- `win/http.rs` `Browser.LoadURL` detour: when it says yes, `shell::open_in_system_browser`
  hands the URL to `ShellExecuteW("open")` on a short-lived thread (COM initialised there, so the
  game's main thread never waits on the shell), and the webview loads a `data:` page reading
  "Continue in your browser" in place of the account page.
- `ShellExecuteW` is called through shell32's export, so our own detour sees it and passes it
  through: the URL is no third-party login page.

### Decisions

- **Path, not action.** The detour only sees the URL, the action is the fragment the game
  appends; every account page the sdk serves sits under `/login-platform/`, so new ones follow.
- **Actions found** under that path: register (`#/email-register`) and forgot password
  (`#/forgot-password`). Both open externally; any other fragment there does too.
- **`data:` page, not closing.** `Browser.LoadURL` holds no handle to the game's panel, and
  closing it would mean hooking the game's UI code. The panel keeps its own close button.
- **Social login unchanged.** It goes through `ShellExecuteW` on
  `/single-page/third-party-oauth.html`, which never matches `/login-platform/`.

### Compatibility

- **Old client, new sdk:** serde ignores the unknown `externalAccountPages` field; pages stay
  in-game.
- **New client, old sdk:** the field is missing, `AccountPages::InGame`; pages stay in-game.
- **New client, `config.toml` or offline edition without `--server`:** no `server.json`,
  in-game.

## Tests

- sdk `http/patch.rs`: `server_json_body` with the flag on carries `externalAccountPages: true`
  in the golden JSON; with it off the key is absent. sdk `config.rs`: the option defaults to
  false and reads `true`.
- client `keys.rs`: `parse_server_json` gives `SystemBrowser` for `true`, `InGame` for `false`
  and for a missing field.
- client `redirect.rs`: `opens_in_system_browser` after `rewrite_url` for register and forgot
  password (yes with `SystemBrowser`, no with `InGame`), a non-account sdk URL, the social login
  URL, and a `/login-platform/` path on the dispatch origin (no).
- No unit test for the detour, the `ShellExecuteW` call or the `data:` page: in-game checks
  `PLT` below.

## In-game checks

Recorded in `docs/CATALOGUE.md` under the client's server-URL feature.

- With `external_account_pages = true`: "Register now" logs the open in the patch log and the
  system browser opens the sdk's register page; the webview shows "Continue in your browser".
- With it off: "Register now" opens in the in-game browser as before.

## Progress

- [12-13-2026] (02:02:00) Built, reviewed and checked in-game on the test client against the
  local all-in-one, with `--server` naming a copy of its `server.json` plus
  `"externalAccountPages": true`. "Register now" and "Forgot password?" opened the sdk page in the
  system browser and the webview showed the stand-in page; its back button returned to the login
  panel. Without the field both pages opened in the game's browser as before.
