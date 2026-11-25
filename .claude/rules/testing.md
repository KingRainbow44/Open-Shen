# Writing tests

`rust.md` covers how a test is named and where it lives. This file covers whether a test gets
written at all, and in what order relative to the code.

## Decide first: unit test, in-game check, or nothing

Not everything gets a test. A test earns its place the same way a comment does: it catches a
mistake a competent stranger would make, and would otherwise ship silently.

**Write a test** for logic that runs in-process and can break without anyone noticing:

- codecs, wire formats and protocol framing (golden bytes, round trips)
- crypto, key derivation, checksums
- parsers and loaders for config, resources and excel data
- state machines, timers, retry and expiry rules
- calculations with a known right answer: formulas, ID packing, bit flags
- values that must match something outside the file (see `rust.md`)

**Write nothing** for:

- getters, constructors, re-exports and one-line delegations
- wiring: spawning tasks, registering handlers, building a router
- what the compiler or type system already proves
- the behaviour of a dependency (`tokio`, `prost`, `serde`)
- log output

**Check it in-game** when the behaviour only shows up against a real client. `open-shen` is a game
server, so a lot of it is:

- scene entry, entity spawning, visibility and sync
- movement, combat, abilities and anything the client simulates alongside us
- quests, dialogue, UI state and anything the player sees
- which packets the client expects, in which order, at which moment

Don't fake a client to unit test these. A mocked session asserts that the server sends what the
author believed the client wants, which is the exact belief that needs checking. Record it for
in-game testing instead (below).

Mixed code is common: a handler that computes something, then sends it. Pull the computation into
a plain function and test that; the send stays an in-game check. Extract a function, not a trait
or a mock layer, since `rust.md` bans single-implementation traits.

## Test-driven, in this order

1. **Design.** Before any code, write down the types, signatures and behaviour the change needs,
   in the plan or a `docs/agents/` file. Include the decision above: which parts get tests, which
   get an in-game check. Short is fine; it has to exist.
2. **Tests.** Write the tests against that design. Stub the implementation with `todo!()` so the
   suite compiles, then run it and watch each test fail. A test that passes before the
   implementation exists is testing nothing.
3. **Implementation.** The least code that turns the tests green.
4. **Clean up** with the tests still green, then run the full gate from `rust.md`.

Backtracking is expected. When a test or the implementation shows the design is wrong, go back to
step 1, fix the design, then fix the tests to match it. Change a test because the design changed,
never because the implementation disagrees with it.

Code with no unit tests (pure wiring, in-game-only behaviour) still goes through step 1. It skips
step 2 and gets its in-game note written instead.

## Recording in-game checks

In-game checks live in `docs/CATALOGUE.md`, nested under the feature they prove; its "How to use"
section holds the format, the IDs and the tags. When the catalogue has no feature for the
behaviour, add one (the next free ID of its area, in its sub-area) in the same change. `INDEX.md`
files carry no checks.

Each check is a Markdown checklist item nested under its feature, two spaces in. It starts with
`**In-game:**` so the full list is one grep away, then names what to do and what should happen.
One item per check; a feature can carry several.

```md
- [x] **WLD-<n>** Scene entry handshake: the client loads the scene and spawns the avatar.
  - [ ] **In-game:** log in fresh, teleport to a waypoint in another scene; the loading screen
    should clear and the avatar spawn on the waypoint.
  - [x] **In-game:** log in fresh; the avatar spawns at the last saved position.
```

```sh
grep -n -- "^ *- \[[ x]\] \*\*In-game:" docs/CATALOGUE.md
grep -n -- "^ *- \[ \] \*\*In-game:" docs/CATALOGUE.md
```

The second grep lists only the checks nobody has run yet. `docs/CHECKLIST.md` orders them into
batches with the open bugs and unbuilt features; update it in the same change when an item opens
or closes.

- `[ ]` means not yet seen working against a real client. Every new check starts here.
- `[x]` means you, in this task, ran it against a real client and saw the expected result. Tick
  it for nothing less: not for passing unit tests, not for a clean server log, not on another
  agent's word.
- A check that fails gets a `FAIL <date> <id>: <what was seen>` line nested under it, kept until
  the check passes.
- A ticked check stays in the catalogue. When you change the code behind it, untick it, then run
  it again.
- Delete the item when the code it describes is removed or reworked past it, same as a stale
  comment.

## Running in-game checks

Reaching a real client is machine-specific, so the steps live in `AGENTS.local.md`. Run a check
only when that file exists, describes how, and you were not told to leave the game alone.
Otherwise record the check and stop there.

In the final report to the user, list every in-game check the change added, ticked or unticked,
split into run and not run. For each one run, say what you saw. A change verified only by its unit tests, or
by a clean server log, is not verified, and the report must not say it works.
