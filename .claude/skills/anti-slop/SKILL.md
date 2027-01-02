---
name: anti-slop
description: Keeps Open Shen code a human can read, review and maintain, and stops the golfed, oversized, magic-number-filled, silently-failing, wrong-style code that long-horizon coding agents drift into. Companion to `.claude/rules/`, with Rust and Bevy ECS specifics and a diff checker that drives clippy. Use whenever writing, editing, refactoring or reviewing code, tests, scripts or embedded Lua/SQL/HTML in this repository, and especially during multi-step or autonomous work, subagent runs, or cleanup of agent-written code. Trigger even if nobody mentions code quality. If you are about to edit a file through a shell one-liner, add a numeric literal, grow a long function, add a free function that takes the same argument as its neighbours, or start a task that could outgrow one sitting, read this first.
---

# Anti-slop code

Agents trained to finish long tasks cheaply drift toward code that is cheap to emit and expensive
to read: golfed one-liners, string-splice edits, mystery integers, silent bail-outs, and diffs
nobody can review. This skill is the counterweight.

## How this fits the repository

This skill is a companion to `.claude/rules/`. Those files are binding and this one adds to them;
**where they disagree, the rule file wins.** Known cases, already settled in the text below:

- **Comments** follow `comments.md` in full. This skill adds nothing to their shape or density.
- **Test names** are full sentences, as `rust.md` says. No length cap. Its own model name has an
  `_and_` (`advertised_ip_rejects_loopback_and_wildcard`), so `_and_` means two tests only when
  the halves are separate behaviours.
- **Traits** need two implementations (`rust.md`). Never fix a free-function clump with a
  one-implementation extension trait.
- **`let ... else`** stays the guard idiom (`rust.md`). Rule 10 says when its silent exit is wrong.
- **Golden byte buffers** stay in protocol tests (`rust.md`). Rule 13's fixture advice is for
  machine code and layouts, not captures.
- **Commits** happen only when asked and follow `commits.md`. Small diffs, yes; "why" essays in
  the message, no.
- **Glob imports** follow `rust.md`: a `prelude` or a test module's `use super::*`, nothing else.

## The one idea

**Committed code is for the next human reader. Token cost is not a criterion.**

Terseness that saves you tokens costs a reviewer minutes. "Committed" includes tests, fixtures,
scripts, Lua bodies in script tests, SQL in migrations and HTML in `src/open-shen-sdk/static`.
Slop shows up most where code feels one step removed from "real" code; hold those to the same bar.

## Rules

### 1. Write it the way a formatter would
`rustfmt` and Prettier own Rust and TypeScript (see `rust.md`, `typescript.md`). For what no
formatter touches (Lua and SQL inside strings, HTML, CSS, Python scripts), copy the surrounding
file: one statement per line, real indentation, spaces after commas.

### 2. Edit with the edit tools
Change files with the edit tool, not a `python - <<'PY'` script of `.replace()` calls or a chain
of `sed`. A splice script hides what changed, and `str.replace` silently no-ops when its needle is
missing. A truly mechanical bulk change (the same line added to 60 manifests) gets a readable
script written to a file, run once, then a look at `git diff --stat`.

### 3. One layer of tooling
No Python that spawns Node that spawns PowerShell. Write the script to a file where it runs and
call it directly; every interpreter layer is another place quoting breaks.

### 4. Name every magic value
No bare integer standing in for meaning: command ids, ports, retcodes, thresholds, durations,
list slots. A set of related values is an enum with `const` accessors (`rust.md`), a unit lives in
the type or the name (`Duration`, `DAY_SECS`). A universal unit conversion (milliseconds per second)
may stay a bare literal, or use one shared constant; never a local constant that only renames it.
If a number came from the official server and you can't name it, see
`docs/agents/079_SERVER_DATA.md` before shipping it.

### 5. Match the codebase, not your habits
Before writing, read two or three neighbouring files and copy their idioms. If a construct appears
nowhere else in the repo, it doesn't belong in your diff; a `grep` settles it.

### 6. Small functions, one job
Aim for 40 lines, stop at 100, keep nesting to at most six levels. Past 40, a function that runs
several steps in a row (validate, build, register, respond) becomes helpers named for the steps;
blank lines between the steps are not enough. A function that fills five maps in one pass is five
functions, and the top one reads like a table of contents. Files past about 800 lines outside their
tests are usually two modules sharing a name.

### 7. Keep test scaffolding out of production
A probe or helper written so a test can assert something lives under `#[cfg(test)]`, in a
`testing.rs` behind `#[cfg(test)] mod testing;`, or behind a `test-*` feature. When production
code starts calling it, stop: that dependency is a design bug.

### 8. Comments
`comments.md` governs. One addition: don't let a comment claim more rigor than the code has. If an
invariant matters, enforce it with a type, an assertion or a test.

### 9. Notes and plans are code too
Plan and progress files follow `docs/agents/README.md` and get edited with the edit tool. If task
ids reach a third level (`8b2`), the plan has lost its shape: write a fresh short one and check in.

### 10. Make failure visible
A caller must be able to tell "nothing there" from "gave up". Return a typed outcome (a
`thiserror` enum, or `found / missing / ambiguous`) or record a diagnostic the caller can list.
Six silent exits in one function means it needs an outcome type. `None` and a bare `return;` are
for things that are legitimately absent. See the Bevy notes below for where that line sits here.

### 11. Types, not strings or tuples
A fixed set of keys is an enum. Errors get variants, not `Error(String)`. A tuple in a signature
or a struct field with three or more fields, or two of the same primitive, becomes a struct: a
`(u32, u32)` return never says which is the schedule and which is the day. A local `let` tuple
that dies in the same function is fine.

### 12. One name per meaning, and name the shapes too
`1000` meaning milliseconds per second in one place and a percent cap in another needs two names.
Repeated byte patterns become named consts, repeated condition chains become named predicates, and
a slice pattern in a `match` beats index checks after `len() == 2`.

### 13. Tests are small and read like data
One behaviour per test. A name with `_and_` is a question, not a verdict: it is two tests only
when the halves are separate behaviours, and one test when they are one behaviour seen twice
(`advertised_ip_rejects_loopback_and_wildcard`). Case tables use a struct with named fields.
Build machine-code or layout fixtures with a helper and labels, not hand-patched offsets. A
300-line test is a program.

### 14. Libraries don't print; modules stay shallow
No `println!`, `eprintln!` or `dbg!` in library code; log through `tracing` (`rust.md`). CLIs,
`main.rs` and tests may print. Keep module paths to about four levels with names that say what's
inside.

### 15. Behaviour lives with its data
If a function's first argument is a data type the crate owns, it's a method on that type. A pass
that fills five maps becomes a struct whose fields are those maps. Return values rather than
filling `&mut` out-parameters. Free functions stay right for stateless helpers, constructors,
handlers, bindings and anything whose first argument is a foreign or context type (next section).
No empty `Manager`/`Utils` structs; a method that never reads `self` is a free function in costume.

## Rust and Bevy ECS

The game server runs on `bevy_ecs`, which changes what some rules mean.

- **`World` is foreign.** `fn x(world: &mut World, player: Entity, ...)` is the house shape for
  handlers, observers and cross-feature APIs. Don't wrap it in a `WorldExt` trait or a context
  struct. The same goes for this repo's context types (`ScriptCx`, `ContentCx`, `RuntimeEnv`, any
  `*Cx` or `*Env`): handlers and script bindings take them first by design.
- **Pull logic off the `World` onto owned data.** The clump worth fixing is the one where the
  logic only needs a component or resource: `fn ready_at(cd: &Cooldowns, ...)` belongs on
  `impl Cooldowns`. That move is also the extraction `testing.md` asks for, since a method on a
  component tests without a `World`.
- **Read, then write.** Borrow resources, compute into owned values, then take `&mut World` to
  apply. Don't `.clone()` a whole table resource to dodge the borrow checker; reach for
  `World::resource_scope` when you truly need both at once.
- **`let ... else { return; }` is fine** in a `()` handler when the thing is legitimately gone: a
  despawned entity, a player who logged out. It is wrong when the caller answers the client: a
  `Req` handler whose refusals all become one `Retcode::FAIL` returns a `thiserror` enum mapped to a
  `Retcode` instead. A per-player component with a natural default uses
  `entry::<C>().or_default()` or `unwrap_or_default()`, not a bail.
- **`?` on an `Option` and `.ok()?` are silent exits too.** Count them.
- **Same name, many modules.** `register` and `install` in every feature crate are the plugin
  convention, not a missing trait.

A worked before/after of all of this is in `references/anti-patterns.md`, entry 1.

## Clippy

Clippy parses the code, so it beats any regex at size and shape. Two layers:

- **The CI gate** (`rust.md`) denies `dbg_macro` and `excessive_nesting` above six levels for
  every crate, through `[workspace.lints.clippy]` and `clippy.toml`. A new crate inherits them with
  `[lints] workspace = true` in its `Cargo.toml`.
- **The checker's clippy pass**, opt-in with `--clippy` in diff mode, runs clippy on the packages
  a diff touches with stricter limits the existing code can't meet yet: `too_many_lines` (100),
  `too_many_arguments` (more than five parameters) and `print_stdout`/`print_stderr` outside
  tests and `main.rs`. It reports only functions and lines the diff touched, so you hear about the
  function you just grew, not the backlog.

An `#[allow(clippy::...)]` follows `rust.md`: narrowest item, one-line reason why the lint is
wrong here. "Splitting it is work" is not a reason.

## Before you finish: review your own diff

1. Run the checker from the repository root:
   ```bash
   python3 .claude/skills/anti-slop/scripts/check_slop.py --diff main
   python3 .claude/skills/anti-slop/scripts/check_slop.py --staged
   python3 .claude/skills/anti-slop/scripts/check_slop.py crates/open-shen-feature-gacha
   ```
   On Windows, use `python` when `python3` only opens the Microsoft Store alias.
   `--diff main` compares the working tree, uncommitted work included; `main...HEAD` would see
   commits only. Git skips untracked files, so `git add -N` new ones first. Once before you
   report, add `--clippy`, which re-checks the touched packages. Every hit is
   a hint: judge it, fix the real ones, and say in your report which ones you left and why.
2. Read the diff as a reviewer who hasn't seen this session. Could they follow each hunk without
   the transcript? Is every constant named? Can a failure be told apart from an empty result? Is
   anything test-only reachable from production?
3. Fix problems now. "Clean up later" doesn't come.

## Scope and runaway guard

Long autonomous runs are where this goes worst: the code gets stranger the longer nobody looks.

- **Set a budget first.** State the goal, what "done" looks like, and a rough ceiling on files and
  lines. A task spanning sessions or agents writes it in a `docs/agents/` plan file.
- **Keep diffs reviewable in one sitting**, a few hundred changed lines. Commit only when asked,
  per `commits.md`.
- **Stop and ask** when the diff blows past the budget, you're building infrastructure for the
  infrastructure, task ids keep nesting, the same failure bites three times, you added something
  only to satisfy a test, or you can't explain a piece in two sentences. `AGENTS.md` already says
  to stop when instructions conflict; this widens it.
- **Don't grow the task.** List follow-ups in your report instead of doing them.
- **Same behaviour unobserved.** When you delegate code work, tell the subagent to read this skill
  and the rule files for its languages before writing anything.

## Reviewing or cleaning up agent-written code

Read `references/field-guide-agent-drift.md` first: the measured tells, the ones that turned out
not to be tells, and a cleanup protocol. Baseline with `check_slop.py --summary src crates`, then
fix in value order (visible failures, types and names, ownership, size, tests, noise) as small
behaviour-preserving changes with the gate green after each. Before flagging a tell, check that it
separates good from bad code in this repo; a rule that fires on the hand-written half is a
preference, not a finding.
