---
paths:
  - "**/*.rs"
  - "**/*.ts"
  - "**/*.tsx"
  - "**/*.js"
  - "**/*.jsx"
  - "**/*.mjs"
  - "**/*.cjs"
---

# Blank lines and statement order

`comments.md` bans most comments, so a function body explains itself through its paragraphs: a
blank line marks where one step ends and the next begins. The goal is a reader who sees what each
stretch of code is for at a glance, before reading any single line.

`rustfmt` and Prettier keep single blank lines between statements, collapse runs to one, and
strip them at the start and end of a block. `rustfmt` does not format inside brace macros like
`tokio::select!`, so there the author does its job too.

## Two lenses

There is no fixed line between these two. For each stretch of code, weigh both.

- **Subject.** Statements working on the same name, or doing the same step, belong together. A
  paragraph usually opens with the declaration that introduces a name and carries on through the
  statements that fill, check or finish it. A blank line goes where the subject changes.
- **Syntax.** A change of statement kind is a natural break: declarations (`let`, including
  `let ... else`), calls (expression statements, including `let _ = ...`), assignments, blocks
  (`if`, `match`, `loop`, `for`, `while`, `select!`, an `async` block or braced closure), and the
  result. Lines of the same shape read best side by side.

## Examples

```rust
/// Phase `Opening` on the granted game, so node's down notice for it reaches the session.
pub(super) fn open_tunnel(
    &mut self,
    grant: Grant,
    transfer: Option<TransferTarget>,
    handle: &SessionHandle,
) {
    handle.set_game(Some(grant.game));

    let uid = logged_in_uid(handle);
    let fresh = transfer.is_none();
    let (deps, context) = (self.deps.clone(), self.context.clone());

    self.pending = Some(Box::pin(async move {
        let ready = deps.tunnel(grant.game).await;
        if let Err(error) = &ready {
            report_unreachable(&deps, &context, grant.game, error).await;
            if fresh {
                abort_login(&deps, &context, uid, grant.epoch).await;
            }
        }

        Step::TunnelReady(ready)
    }));

    self.phase = Phase::Opening { grant, transfer };
}
```

- `set_game` is a call unrelated to its neighbours, so it stands alone.
- The `uid`, `fresh`, `deps, context` run only feeds the larger `self.pending`, so the lenses
  disagree and syntax wins: the run stands apart. `self.pending` and `self.phase` are different
  state, so they are separate steps.
- Inside the `async` block, `let ready` touches the `if let Err` that checks it.

```rust
pub(crate) fn assemble(self) -> Result<Built, BuildError> {
    let omitted = |plugin: &Plugin| self.omitted.iter().any(|out| out.name == plugin.name);
    if let Some(core) = CORE.iter().find(|plugin| omitted(plugin)) {
        return Err(BuildError::CoreOmitted(core.name));
    }

    let mut registrar = Registrar::new();
    for plugin in CORE.iter().chain(&self.plugins) {
        if !omitted(plugin) {
            registrar.add(*plugin);
        }
    }
    registrar.add(crate::login::plugin());
    registrar.add(crate::seam::PLUGIN);

    let registry = registrar.finish()?;
    if let Some(pulled) = self
        .omitted
        .iter()
        .find(|plugin| registry.plugins().contains(&plugin.name))
    {
        return Err(BuildError::OmittedButRequired(pulled.name));
    }

    let commands = CommandRegistry::new(self.commands)?;
    let mut offline_ops = OfflineOpTable::new();
    for (kind, handler) in self.offline_ops {
        if offline_ops.insert(kind, handler).is_some() {
            return Err(BuildError::DuplicateOfflineOp(kind));
        }
    }

    Ok(Built {
        registry,
        commands,
        offline_ops,
    })
}
```

- Build: `let mut registrar` keeps its `for` and the `add` calls that finish it, with no blank
  lines around the block. Subject wins.
- Check: `omitted` and `registry` each touch the guard that validates them, even a multi-line
  one. Guards sit where their inputs exist; they are not hoisted to the top.
- Gather: `commands` and `offline_ops` join the loop that fills the last of them.

```rust
/// Returns the live task for `key`, or spawns one; a stopped or stopping handle is replaced.
pub fn get_or_start(&self, key: WorldKey, env: &RuntimeEnv) -> WorldHandle {
    let mut worlds = self.worlds();
    if let Some(handle) = hand_out(&mut worlds, key) {
        return handle;
    }

    let (tx, rx) = mpsc::channel(env.config.inbox_capacity);
    let id = WorldTaskId(self.next_id.fetch_add(1, Ordering::Relaxed));
    let stopping = Arc::new(AtomicBool::new(false));
    let handle = WorldHandle {
        key,
        id,
        tx,
        stopping,
        finished: CancellationToken::new(),
    };

    let span = info_span!("world", kind = ?key.kind, owner = key.owner.0);

    let task = task::supervise(key, id, rx, env.clone());
    let finished = handle.finished.clone().drop_guard();
    let task = async move {
        let _finished = finished;
        task.await;
    };
    self.tasks.spawn(task.instrument(span));

    let listed = Listed {
        handle: handle.clone(),
        handed_out: Instant::now(),
    };
    worlds.insert(key, listed);

    handle
}
```

- `stopping` and the `WorldHandle` literal share a paragraph: same kind of statement building
  the same subject, so both lenses agree, unlike the run before `self.pending` in `open_tunnel`.
- `let span` stands alone though only `spawn` reads it. Tracing is its own subject.
- The task paragraph keeps an `async move` block and a `spawn` call with its `let`s, because it
  is all one task. Subject wins; shadowing (`let task` twice) is a hint that lines are one step.
- `listed` touches the `insert` that consumes it.

## Other cases

- A short run of resets back to a starting state is one step, even across kinds.
- The same call, or the same assignment target pattern, repeated stays together.
- A log line touches the `return`, `continue` or `break` it explains.
- A multi-statement match arm body follows these rules as a block. Put blank lines between arms
  only when most arms are multi-line.
- Loop, closure and `async` bodies are blocks; the rule restarts inside them.

## Hard rules

- **Short blocks get none.** A block of four statements or fewer, counting nested statements and
  including function bodies, gets no blank lines. Count statements, not lines: `rustfmt` wrapping
  changes the line count.
- **The result stands alone.** Above that floor, the tail expression or final `return` has a
  blank line above it.
- **Comments stay attached.** A `//` comment belongs to the statement below it, never split from
  it by a blank line.
- **Blank lines never replace a section-header comment.** If a paragraph seems to want one, pull
  it into a function named for what it does (see the table in `comments.md`).

## Ordering

Independent declarations may be reordered when nothing can observe their order: they share no
state, neither holds an `.await`, no `?` or panic whose order matters, no guard with `Drop`, and
no shadowed name. `get_or_start` swaps `mpsc::channel` and `fetch_add` on these grounds. When in
doubt, don't.

Within a run, lines with the same opening go together, and the odd shape (a tuple destructure, a
multi-line expression, the longest line) goes to an edge of the run, never buried in the middle.
It went last in `open_tunnel` and first in `get_or_start`.

## Applying it

- It applies to functions you write, and to functions you rewrite enough that most of their lines
  change. Don't respace the rest of a function you are only lightly editing.
- Respacing existing code is its own `chore:` commit with blank-line changes only. Reordering
  existing statements is `refactor:`, in a separate commit. Neither is ever mixed into a
  functional change (see `commits.md`).
