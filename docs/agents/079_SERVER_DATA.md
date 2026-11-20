# Human - Server Data

For the avatars, the **client recovery** is the best way for that.

*For other things, such as the upcoming features for future quests, Lua groups, etc.* **make
careful note of how to recover them** from __server-side data__.

"Note what packets we would have to record and how to record the data in each in order to create
the resources that we do not have, precisely because they are server-sided."

Some data (like Lua controller scripts) may never be recovered, as they are server-side-only. But,
if you record them, we are able to make guesses toward them in the future.

Put this in a centralized place so that way, it is easy for agents to build server-side packet
recovery tools in the future. We need a **central hub** that all agents from here on out (and you
should deploy a sub-agent to collect all the existing data) will write to when they encounter a
truely "server-side-only" resources problem.

---

# Agent - Server Data

The hub for resources the server needs that neither the supplied pack nor the 7.2 client holds,
because only the official server ever had them. Each entry says what is missing, who needs it, and
which packets a recording of real play would have to capture to rebuild it, field by field. A
future recovery tool reads this file as its spec.

## What belongs here

- **Here:** data that lives only on the official server: server-side Lua (group, controller and
  quest scripts), server-only excel columns and tables, drop and reward tables the client never
  receives, server timers and schedules, and anything else no client file carries.
- **Not here:** data the 7.2 client holds in its binary or assets, even when the supplied pack
  lacks it (the Pyro, Hydro and Cryo traveler ability groups, plan 056). Recover that from the
  client and record the gap in the owning plan.
- **Not here:** pack rows that are merely empty or absent but could be filled by hand from known
  game data; `docs/wiki/missing-resources/` lists those.

Not sure which? Write the entry, mark `Recoverable` as `unknown`, and say what would settle it.

## Writing an entry

Every agent that meets a server-side-only gap adds an entry here in the same change, and links it
from the owning plan's text (`079#<anchor>`). Append to the end of `## Entries`; never edit
another agent's entry except to add a dated line under it. Keep it to what a recovery tool needs.

```md
### <Resource name>

- **Plans:** `NNN_NAME.md` (crate or file that reads it).
- **Missing:** the table, script or field, and what the server does without it today.
- **Why server-side:** why no client file carries it.
- **Packets:** each message to record, with direction, the 7.2 cmd id if known (or "unmapped"),
  and the in-game action that makes the server send it.
- **Derivation:** which fields of each packet map to which resource field, and how many
  recordings it takes (one per group, per level, per day of a schedule).
- **Recoverable:** full | partial (say what stays a guess) | guess only | unknown.
- **Recorded:** `[MM-DD-YYYY]` and plan or task.
```

## Entries
