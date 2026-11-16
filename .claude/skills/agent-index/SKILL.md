---
name: agent-index
description: How this repository's `INDEX.md` files are read, created and kept true. Use it before exploring a folder you don't know, whenever a change adds, removes, renames or moves a file or folder, when recording an in-game check, when a human dictates a note about a file, and when asked to index, map or document a folder's layout. Use it even when nobody says the word "index"; a moved file with a stale entry is the failure this skill exists to stop.
---

# Agent Index

An `INDEX.md` describes the folder it sits in so the next agent doesn't have to
research the layout again. That only works while the index is true. A missing
entry costs one search; a wrong entry sends an agent to edit the wrong file and
it never finds out why. Every rule below comes from that trade: when in doubt,
write less.

## The format

Every index has the same four parts, in this order:

```md
# Index of `kcp/`

KCP reliability layer: segment codec, send and receive windows, retransmit timers.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

- `src/segment.rs`: Field order matches the client byte for byte. Do not reorder.

---

- `src/congestion.rs`: Congestion window, slow start, fast recovery.
- `src/segment.rs`: `Segment` encode and decode, header layout, golden-byte tests.
- `tests/`: Round trips against captured client traffic.
```

1. **Title.** `` # Index of `<folder>/` ``, where `<folder>` is the real name of
   the folder holding the file.
2. **Description.** One or two sentences on what the folder is for.
3. **`## Notes`.** The human's section. It stays in the file even when empty,
   comment included.
4. **`---`, then the agent's entries.** Exactly one `---` line in the file, with
   a blank line on both sides. Everything below it is yours to maintain.

An entry is one list item: a backticked path, a colon, then the description.

- Paths are relative to the index's own folder. Folders end in `/`. No `./`
  prefix, no `../`, no absolute paths.
- Sort entries by path, in plain byte order (uppercase before lowercase, the
  order the check script enforces). Two agents adding entries then land on
  different lines and don't collide in a merge.
- One or two lines each. Name what lives there in the words someone would type
  into `grep`: type names, protocol names, the feature. Say what the file is,
  not how it works; the file already says how.
- An entry may carry `**In-game:**` checks: checklist items (`- [ ]`, `- [x]`)
  nested two spaces under it. `.claude/rules/testing.md` owns that format and
  says when a box may be ticked. Nothing else is nested under an entry.

## Reading

Before working in a folder, read its `INDEX.md` and the `INDEX.md` of every
parent up to the repository root. A parent's notes cover everything under it.

- Treat `## Notes` as instructions from the human, with the same weight as
  `AGENTS.md`. If a note says a file is off limits, it is off limits.
- Treat the entries below the line as a map drawn by an earlier agent. It is
  usually right. When it disagrees with the code, the code wins, and you fix
  the entry in the same change.

## When to update

Update the nearest index **in the same change** whenever you:

- add, delete, rename or move a file or folder that an index lists, or that
  belongs next to things an index lists;
- change what a listed file is for, so that its description stops being true;
- find an entry that is already wrong.

A rename or delete can leave the old path in more than one index, so search
for it:

```sh
grep -rn "old_name" --include=INDEX.md .
```

If the task is read-only (the user asked a question and nothing else), don't
write to an index on the side. Mention the stale entry in your answer instead.

## When to create

Create an index when one of these is true:

- you have something to record in that folder and it has no index (an in-game
  check, a note the human dictated);
- you had to open several files just to learn how the folder is laid out, the
  layout isn't obvious from the names, and no parent index already covers it.

Don't create one for a folder with a handful of self-explanatory files, and
never for a folder you haven't read. Most folders need no index of their own:
a line in the parent's index is enough.

To create one, copy `references/template.md`, replace every placeholder, and
delete any example line you didn't replace. Then add a one-line entry for the
new folder to the nearest parent index, if a parent index exists.

## What goes in, what stays out

- **Only what you verified.** Describe a file after opening it, never from its
  name. If you didn't read it, leave it out. Nothing needs to be complete.
- **One home per fact.** A file is described in the nearest index above it and
  nowhere else. When a child folder has its own index, the parent keeps one
  line for the folder and the details live in the child.
- **Skip what the name already says.** `Cargo.toml`, `mod.rs`, `README.md`,
  lockfiles. Skip generated and ignored paths too (`target/`, anything in
  `.gitignore`).
- **No history and no status.** "Recently refactored" and "work in progress"
  rot within a week. Plans and progress go in `docs/agents/`.
- **Keep it small.** When an index passes 40 entries, give the busiest
  subfolder its own index and collapse its entries into one line.

## The human's section

Never add, reword, reorder or delete anything under `## Notes`, including
typos. Two exceptions:

- The human tells you to write a note. Put their words in verbatim.
- Your change makes a note false (it names a file you renamed, say). Still
  don't edit it. Tell the human which note and why in your final message, so
  they can decide what it should say now.

Your own warnings and observations go below the line, on the entry they
belong to.

## Check before finishing

After touching any index, or any file an index lists, run:

```sh
python3 .claude/skills/agent-index/scripts/check_index.py
```

It walks every `INDEX.md` and fails on a dead path, a wrong title, a missing
or duplicated `---`, a missing `## Notes`, and unsorted or duplicated entries.
It can't tell whether a description is true. That part is still on you.
