---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
  - "rustfmt.toml"
  - "rust-toolchain.toml"
---

# Rust code standards

Comment rules live in `comments.md` and blank-line rules in `whitespace.md`; both apply in
full. This file covers what's specific to Rust: formatting, the comment forms Rust has, errors,
logging, structure and tests.

For anything this file and `comments.md` don't cover, fall back to the `rust-skills` skill
(`.claude/skills/rust-skills/SKILL.md`, one rule per file under `rules/`). Where it disagrees with
this file, `comments.md`, `whitespace.md` or `testing.md`, the repository rule wins. Known cases:

- `doc-errors-section`, `err-doc-errors` and `doc-examples-section` ask for `# Errors` and
  `# Examples` sections; `comments.md` restricts both.
- `doc-all-public` and `lint-missing-docs` want every public item documented; `comments.md` wants
  a comment only where it earns its place.
- `obs-structured-fields` puts values in fields; "Logging" below interpolates them.
- `test-mock-traits` and `test-mockall-mocking` add traits for mocks; `testing.md` rules them out.

## Toolchain and formatting

- **Edition 2024**, inherited from `[workspace.package]`. Member crates write
  `edition.workspace = true` (and the same for `version`, `license`, `publish`) instead of
  repeating values.
- Shared dependencies are declared once in `[workspace.dependencies]` and pulled in with
  `dep = { workspace = true }`. A member crate pins its own version only when it has to differ.
  Keep `[workspace.dependencies]` sorted by name, so two agents adding one don't collide.
- The workspace has two homes for crates: `crates/*` for the server's internal libraries, `src/*`
  for user-exposed code (`AGENTS.md`, "Architecture"). New crates go in whichever matches, named
  `open-shen-<name>`.
- Every folder under `crates/` and `src/` must hold a `Cargo.toml` and a `src/lib.rs` or
  `src/main.rs`. The workspace globs both folders, so one empty crate folder fails every `cargo`
  command for everyone. Never create a crate folder without them.
- **rustfmt**: `max_width = 100`, `tab_spaces = 4`, `newline_style = "Unix"`,
  `struct_lit_width = 50` (short struct literals and patterns stay on one line). `rustfmt.toml` is
  the authority; never hand-format around it. `.editorconfig` carries the same 100 for `*.rs`.
- The toolchain is pinned in `rust-toolchain.toml`. Don't use features newer than the pin, and
  don't move the pin as part of another change.
- Never commit formatting changes mixed into a functional change (see `commits.md`).

### CI gate

Every change must pass, locally, from the repository root, before it's committed or reported as
done:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Run all three, in that order, on the whole workspace, never on one crate. If the gate fails in
code you didn't touch, report it; don't fix it and don't skip the gate.

CI runs more than these three. When a change touches one of these crates, also run its extra
steps, copied from `.github/workflows/ci.yml`:

- `gate`, `proto`, `protobuf-compiler`, `protobuf-fixtures`: clippy and tests with the
  runtime schema features on.
- `transport`, `node`, `multi`: the `--ignored` JetStream tests, which need the NATS container
  that file starts. Without Docker, report them as not run.

Clippy warnings are errors. Fix the cause; an `#[allow(clippy::...)]` needs a one-line comment
naming why the lint is wrong for this case, and lives on the narrowest item possible, never at the
crate root.

## Comment forms

The general rules (short, few and far between, step comments where the logic earns them,
examples and formats welcome) come from `comments.md`. Rust adds these forms:

### `///` doc comments

A summary line saying what the function does; a detail the caller needs goes below a blank
`///`, one short sentence per line (`comments.md`):

```rust
/// Binds and probes the socket.
///
/// `bind` returns Ok on a port another process still holds.
```

Never restate the signature. `/// Returns the port.` on `fn port() -> u16` is noise, and so is
`/// Creates a new Foo.` on `Foo::new`. No `# Arguments`, `# Returns` or `# Errors` sections that
restate names; a non-obvious error case is one plain detail line.

A rustdoc example block is allowed on public API of a crate meant for outside consumers, since
`cargo test` compiles it. Keep the summary above it to one line.

### `//!` module docs

One line naming what the module is for, or nothing. No prologues describing the algorithm, the
phases or the architecture.

### Constants

A `const` or `static` gets a `///` only when it earns one under `comments.md`: it carries a
constraint, a unit the type can't hold, or a value that must match something elsewhere. The
self-evident one stays bare:

```rust
const MAX_RETRIES: u32 = 3;

/// Below the OS dynamic range, so an ephemeral port can't collide with a reserved one.
const RESERVED_PORT_HI: u16 = 41879;
```

Never let a magic port, mark, command ID or key appear as a bare integer on a code path. When a
set of related values exists, use an enum with `const` accessors rather than loose constants:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Dispatch,
    Gate,
}

impl Listener {
    pub const ALL: [Self; 2] = [Self::Dispatch, Self::Gate];

    pub const fn advertised_port(self) -> u16 {
        match self {
            Self::Dispatch => 21000,
            Self::Gate => 22101,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dispatch => "dispatch",
            Self::Gate => "gate",
        }
    }
}
```

### `SAFETY:`

The only comment tag used systematically, and it's mandatory. Every `unsafe` block gets a
`// SAFETY:` line above it naming why the invariants hold.

Every `unsafe fn` gets a rustdoc `# Safety` section naming what the caller must uphold: the
summary line, a blank `///`, the heading, then one line. Clippy's `missing_safety_doc` accepts
nothing else.

```rust
/// Borrows the receive buffer without copying.
///
/// # Safety
/// `buf` must outlive the returned slice; no `recv` call while the slice is alive.
pub unsafe fn view(buf: &RecvBuf) -> &[u8] { ... }
```

```rust
// SAFETY: `parsed.payload` points into `buf`, which we own for the whole block.
unsafe { ... }
```

Keep `unsafe` blocks as small as possible: one operation per block, so each `SAFETY:` line covers
exactly one claim.

### Struct fields and enum variants

The one place a trailing comment is fine: a short note on a field or variant, where the value and
the note belong together. Prefer a `///` above it when the note is longer than a few words.

```rust
pub enum Command {
    Push = 81,
    Ack = 82,
    WindowAsk = 83, // never sent by the client
}
```

A unit is never a comment, trailing or otherwise. It goes in the type (`rto: Duration`) or the
name (`rto_ms: u32`).

## Errors

**Typed errors in libraries, `anyhow` only in binaries.**

A library crate defines an explicit error `enum` derived with `thiserror`, with `#[from]` on the
error types it wraps. Platform-only variants are `#[cfg]`-gated. Write `Display`, `source()` and
`From` by hand only where the derive can't express them. `anyhow` in a library is banned, because
it erases the type the caller needs to match on.

```rust
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("socket: {0}")]
    Io(#[from] io::Error),
    #[error("decode: {0}")]
    Decode(#[from] DecodeError),
    #[cfg(windows)]
    #[error("initialization: {0}")]
    Initialization(InternalError),
}
```

Binary crates (the server entry points) use `anyhow` freely, with `.context(...)` at boundaries
where the bare error wouldn't say what was being attempted.

- Propagate with `?`. No `.unwrap()` or `.expect()` on fallible input from the network, files or
  config. `expect` is fine for true invariants, and its message names the invariant:
  `.expect("dispatch config validated at startup")`.
- Never swallow an error silently. Either propagate it, handle it, or log it with the reason it's
  safe to continue.
- Validate at trust boundaries (packet decode, config load, HTTP input) and keep the interior
  typed so it doesn't re-validate.

## Logging

Every crate, in `crates/` and `src/` alike, logs through `tracing`. The `log` facade is not used.

- Interpolate values into the message: `warn!("handshake timed out after {elapsed:?}")`. IDs worth
  filtering on (`uid`, `conv`) ride on a span (`info_span!("session", uid = %uid)`), not on each
  line as fields.
- `debug!` and `warn!` carry most of the weight. `info!` is for lifecycle events a human watches
  for: startup, bind, shutdown, a peer connecting. `error!` is for something an operator must act
  on. `trace!` is for per-packet detail and stays off by default.
- Log messages are program output, not comments. Don't reword them during a comment pass.
- Interpolate the error into the message, don't log it on a separate line.

### Throttle hot-path logging

A failing hot path must not storm the log. The house idiom is a power-of-two gate:

```rust
static FAILURES: AtomicU32 = AtomicU32::new(0);
let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
if count == 1 || count.is_power_of_two() {
    warn!("packet decode failed ({count} so far): {e}");
}
```

## Imports

`rustfmt` sorts alphabetically *within* each blank-line-separated group and doesn't regroup, so
grouping is on the author. One shape, always: std, then external crates, then `crate::`/`super::`,
three groups with a blank line between them.

Don't glob-import (`use foo::*`) outside of `prelude` modules and test modules (`use super::*`).

Import the types and constants a file uses instead of spelling out their path at each use:
`KeyPair::generate_for(...)`, not `some_crate::KeyPair::generate_for(...)` three times over.
Module-qualified free functions (`fs::create_dir_all`) are fine.

## Module layout

A crate's `src/` root is not a flat list of every module. Sort files into folder modules as you
write them.

- **Three or more files about one thing share a folder**, even when the folder's name or the fit
  of one file is debatable. A lone file or a doubtful pair stays where it is.
- The root keeps `lib.rs` or `main.rs`, plumbing (`proto.rs`, `error.rs`, `config.rs`, `persist.rs`
  or `save.rs`, `handlers.rs`, and `plugin.rs` when it registers the crate's Bevy plugin),
  test-only modules (`testing.rs`, `fixtures.rs`) and the modules many other crates import by
  path. Any of these may still become the `mod.rs` of its own folder, since that keeps its path.
  A module that only one or two files elsewhere name still moves, and those files are rewritten.
- A folder is named for its domain (`host/`, `weather/`), never `util`, `helpers`, `misc` or
  `common`.
- A folder module is `<folder>/mod.rs`. No `foo.rs` beside a `foo/`, and no inline module that
  declares children (`mod foo { mod bar; }`). The group's head file becomes `mod.rs`, children
  drop the prefix the folder already says (`vintage_booth.rs` -> `vintage/booth.rs`), and a group
  with no head gets a `mod.rs` that only declares its children.
- A new file goes straight into its folder. A change that adds the third file of one kind at the
  root first moves the other two into the folder in their own `refactor:` commit (`commits.md`),
  then adds the new one there.
- A move rewrites every caller to the new path, with no shim `pub use` left at the old module
  path; crate-root API re-exports are fine. A child used outside its folder is `pub(crate) mod`,
  or `pub mod` inside a `pub mod` folder when other crates name its path. The rest stay private.

## Readable structure

Fewer lines isn't the goal; a stranger reading top to bottom is.

- **Name things fully.** `delta_revision`, not `drev`. `session`, not `s` (closures over a single
  short expression excepted).
- **One job per module.** Wire formats, persistence, config loading and generic helpers move out of
  a feature into modules named for them. A private helper called `util`, `helpers`, `misc` or
  `add` inside a feature is the tell.
- **Long iterator chains with nested closures, tuples or `match` inside become a named function**
  with plain loops and `if`s. Short, obvious chains stay.
- **Magic indices become named constants; string-encoded keys become typed fields.** A
  `(u32, String, bool)` passed around more than once becomes a struct.
- **Narrowest visibility.** Default to private; reach for `pub(super)` and `pub(crate)` before
  `pub`. A crate's public surface is deliberate.
- **RAII for leases.** A reserved port, a registered session or a held slot is a guard type that
  releases in `Drop`, not a pair of manual `acquire`/`release` calls.
- **Enums over booleans** for anything with a name: `Direction::Inbound` reads, `true` doesn't.
- **Newtypes for IDs.** `Uid(u32)` and `EntityId(u32)` can't be swapped by accident; two bare
  `u32`s can.
- **Early returns** over nested `if let`. `let ... else` is preferred for the guard case.
- **No speculative abstraction.** No trait with one implementation, no generic parameter with one
  concrete type, no config value that never changes.

## Async

- Use `tokio`. Don't block inside async code; move blocking work to `spawn_blocking`.
- Never hold a `std::sync::Mutex` guard across an `.await`. Use `tokio::sync::Mutex` only when the
  lock must be held across one; otherwise keep the std lock and drop it before awaiting.
- Every spawned task has an owner that can stop it (a `JoinHandle`, a `CancellationToken`, or a
  channel close). No fire-and-forget tasks that outlive their session.

## Tests

- **Test names are full sentences describing the property:**

  ```
  segment_header_round_trips_through_the_codec
  retransmit_fires_only_after_the_rto_elapses
  the_first_ack_after_connect_opens_the_window
  binds_only_stable_global_ipv6_addresses
  advertised_ip_rejects_loopback_and_wildcard
  ```

  No `test_1`, no `it_works`, no `test_` prefix.
- **Unit tests** live in a `#[cfg(test)] mod tests` at the bottom of the file they test.
  Integration tests go in the crate's `tests/` directory.
- **Time is paused, never slept.** Anything with a timeout, TTL or retry uses
  `#[tokio::test(start_paused = true)]` and `tokio::time::advance`. Real sleeps make the suite slow
  and flaky.
- **Pin cross-file constants with a test, not a comment.** When a Rust value must match a shell
  script, a proto file or another language, assert it:

  ```rust
  #[test]
  fn default_port_matches_the_launch_script() {
      assert!(include_str!("../run.sh").contains("DEFAULT_PORT=22101"));
  }
  ```

- **Protocol code gets golden tests**: a captured or hand-built byte buffer decoded, and the
  decoded value encoded back to the same bytes.
- Non-trivial logic (a parser, a codec, crypto, a state machine) leaves at least one test behind.
  A one-line getter doesn't need one.

## What a good small module looks like

Under 100 lines. A `///` on each constant that carries a constraint, none on the rest. A
guard type with `Drop` for anything it reserves. `pub(super)` or `pub(crate)` on everything that
isn't the module's actual API. No prologue, no narration, and a comment only where the next
reader would otherwise get it wrong.
