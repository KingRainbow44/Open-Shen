---
paths:
  - "**/*.rs"
  - "**/*.ts"
  - "**/*.tsx"
  - "**/*.js"
  - "**/*.jsx"
  - "**/*.mjs"
  - "**/*.cjs"
  - "**/*.proto"
  - "**/*.toml"
  - "**/*.sh"
  - "**/*.py"
  - "**/*.yml"
  - "**/*.yaml"
---

# Code comments

Self-documenting code is the standard here. A reader should understand a file from its names,
types and structure; a comment is the exception, written only when the code can't carry the fact
on its own. Most functions get no comment. Plenty of files get none at all, and that's correct.

The bar for every comment is one question: **what would a competent stranger get wrong here?**
If the answer is "nothing", the comment doesn't get written.

## Fix the code before writing the comment

Reach for a comment last. Each of these removes the need for one, and each is preferred over it:

| Instead of a comment explaining... | Do this |
|---|---|
| what a value means | Name it: `const HANDSHAKE_TIMEOUT: Duration` over `Duration::from_secs(5) // handshake` |
| what a block of code does | Pull it into a function named for what it does |
| what a boolean argument means | Use an enum, or a named binding at the call site |
| what an index into a tuple or array holds | Use a struct with named fields |
| what a string-encoded key is made of | Use a typed key, not `format!("group\t{name}")` and a slice |
| the unit of a number | Put it in the type (`Duration`, a newtype) or the name (`timeout_ms`) |
| which states are valid | Make invalid states unrepresentable with an enum |
| the order steps must run in | Encode it in types (a builder, a typestate) where it's cheap |

Only when none of these fit does the fact go in a comment.

## What earns a comment

1. **A trap.** Behaviour the code can't show: a vendor bug, a protocol quirk, an ordering
   constraint, a value that must match something outside this file.

   ```rust
   // The client resends `GetPlayerTokenReq` on a slow reply, so this must be idempotent.
   ```

2. **Extra information the code can't hold**, like an example of the data, a wire format or a
   unit. These are welcome, and often the most useful comment in a file: they show the reader
   what actually flows through the code.

   ```rust
   /// `"id:1"` for each completed point, joined by `,`.
   /// Id, label id, scene, then the level position in tenths.
   /// `session:<uid>` -> `"1"`. Written on heartbeat, expires after 60s.
   ```

   A bare unit is not this kind of comment. It goes in the type or the name (`timeout_ms`,
   `Duration`), never in a `// seconds` note.

3. **A surprising choice.** When the obvious approach was tried or considered and fails, name the
   failure in one clause so nobody "fixes" it back.

   ```rust
   /// Not `0`: the client treats a zero conversation id as "no session" and drops the reply.
   pub const FIRST_CONV: u32 = 1;
   ```

4. **`SAFETY:` on every `unsafe`** in Rust. This one isn't optional; see `rust.md`.

Everything else is already said by the code.

## The shape of a comment

**One line. Always.** About 80 characters of text, hard cap 100 including indent. Doc comments
too: `/// Summary.` in Rust, `/** Summary. */` in TypeScript. If the trap won't fit in one line,
keep the single fact a stranger would get wrong and drop the rest. Two short warnings can share a
line: `fetched live (keys rotate), no region (any node answers)`.

Lead with the claim, then name the failure it prevents. Where possible, name the antagonist: a
client version, a vendor, an OS, a library, the game itself.

```rust
// Retry once: the dispatch server 500s on a cold start.
// Order matters: the decoder mutates `buf` in place.
// Yes, this is O(n^2). n is 12.
// Their docs say this field is optional. It is not.
// Keep in sync with `PacketHead` in the protobuf crate.
```

Each one is a single fact the reader couldn't recover from the code beside it.

### Placement

- Comments sit **above** the code they describe, never trailing it.
- The one exception is a short note on an enum variant or a struct field, where the value and the
  note belong on one line. Never a unit; that goes in the type or the name.
- One space after a period, not two.

### Doc comments

- One line stating the contract, and the consequence of breaking it if that fits. The only longer
  form is the `# Safety` section on a Rust `unsafe fn` (see `rust.md`).
- Never restate the signature. `/// Returns the port.` on `fn port() -> u16` is noise.
- No `@param`, `@returns`, `# Arguments` or `# Returns` sections restating names. A parameter worth
  documenting goes into the summary line.
- A file or module prologue is one line naming what the module is for, or nothing.
- Public API of a crate meant for outside consumers may carry a rustdoc example block, since
  `cargo test` compiles and runs it. That's a test, not prose; the summary above it stays one line.

## Density follows trickiness

Density isn't a target, but expect it to be low: a handful of comment lines per hundred, and
plenty of files with none. A DTO, a thin wrapper, a straightforward
mapping or a module that reads top to bottom gets nothing. A protocol codec, a lock-free state
machine or a routing table gets comments at the exact points where the ordering bites, and still
not a running commentary. Being the hardest file in the crate earns a few comments at the sharp
edges, not one above every branch.

Judge density against the neighbouring files, not an absolute number. If the files next to yours
carry 3 comments and yours carries 30, yours is wrong.

## Never write

- **Narration.** A comment restating the line below it: `// increment the counter` above `n += 1`.
- **Control-flow walkthroughs.** "If the config has keys, use X. Otherwise, if a URL is present,
  build Y. Otherwise, fall back to Z." The `if` chain already says this. Comment the *reason* a
  branch exists, if it's surprising, and delete the rest.
- **Justification essays.** "The reason we do it this way rather than X is..." Name the constraint
  in a clause, or cut it. Whoever changes the code will rediscover the reasoning.
- **The essay block.** Say what it does, argue for the design, supply the evidence, explain what
  breaks under the alternative. Everything after the first clause is padding.
- **Supporting evidence.** Benchmark numbers, capture statistics, sample sizes, percentages. They
  rot, and nobody re-measures them.
- **Module prologues.** A header block restating the file name, naming the algorithm three times,
  listing the phases it implements or describing the architecture. This is the most common agent
  tell, and the first thing deleted in review.
- **Ticket and spec anchors.** Issue IDs, work-package labels, spec section markers, links to
  planning documents. The document moves or dies, and the comment stays and lies.
- **TODOs and FIXMEs.** A note to nobody. Open an issue, or fix it.
- **Tool tags.** `ponytail:`, `NOTE:`, `HACK:` and the like. `SAFETY:` is the only tag; a
  shortcut worth flagging is a trap, written as a plain one-line comment.
- **Section headers inside a function.** `// ---- validation ----`. A function that needs
  signposts needs splitting.
- **Commented-out code.** Git remembers it. Delete it.
- **Comments that only make sense after decoding the code beside them.** Rewrite them in plain
  words, or delete them.

## Punctuation and voice

Write like a developer leaving a note, not an essayist building to a payoff. The signs of drift:
the comment is longer than the code, it runs to several sentences, it builds up to its point
instead of leading with it, or it's stitched together with connective prose.

- **No em dashes.** They're the loudest sign a comment was generated. A comma, a colon or a full
  stop reads better nearly every time. Don't disguise one as ` - ` or `--` either; reword it.
- No unicode arrows (`→`, `⇒`). Use `->` or a word.
- No throat-clearing connectives: 'that said', 'in other words', 'which is why', 'it's worth
  noting', 'note that', 'essentially', 'ultimately'.
- No hedged contrast: "not just X, but Y". Say Y.
- Casual asides are human and fine in moderation, roughly one per few hundred lines:
  `// erm if your ping is above 1 second you're having larger issues lmao`. Seasoning, not a
  voice.

## Comments are a liability

A comment that no longer matches the code is worse than no comment.

- **Move comments with their code.** An extraction or move that drops existing comments is a
  defect, and restoring them is a fix to that move.
- **Fix comments a refactor invalidated.** If a move changes who calls a function or what it
  guarantees, the comment above it gets reworded. That rewording is a bug fix and gets its own
  `fix:` commit (see `commits.md`).
- **Delete comments that stop being true.**
- **Strip anchors when lifting code** from another file or repository, and re-derive the comment
  from what the code does here.

## What a comment pass never touches

String literals, log messages, error text and user-facing strings are program output, not
commentary. A comment pass leaves them alone; editing them changes behaviour.

## Before and after

```rust
// Wrong: four lines, and the second half restates the name.
/// The number of ticks of silence that indicate the world has finished
/// reacting to this waypoint. Used by the quiescence detection logic to
/// determine when it is safe to proceed to the next waypoint.
const QUIESCENCE_TICKS: u32 = 30;

// Right
/// Ticks of silence that count as "the world is done reacting to this waypoint".
const QUIESCENCE_TICKS: u32 = 30;
```

```rust
// Wrong: a prologue at the top of throttle.rs
//! Rate limiting policy.
//!
//! Implements a GCRA (Generic Cell Rate Algorithm) token bucket. GCRA is a
//! rate-limiting algorithm that ... [13 more lines]

// Right
//! Per-peer rate limiting for inbound packets.
```

```rust
// Wrong: seeded vs pinned, argued across seven lines with evidence and alternatives.

// Right
// Seeded, not pinned, so the server's own reply can still correct us.
```

When in doubt, delete it. If the code is unclear without it, fix the code first.
