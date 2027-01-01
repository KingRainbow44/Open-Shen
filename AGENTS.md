# AGENTS.md

Open Shen is a game server written in Rust. These are the project-level instructions for every
agent. `CLAUDE.md` only imports this file, so edit this one.

## Components

Read these files only when relevant. Once relevant, they are binding, not advice.

| Before you...                                  | Read                                  |
|------------------------------------------------|---------------------------------------|
| write or edit Rust or a `Cargo.toml`           | `.claude/rules/rust.md`               |
| need a Rust rule `rust.md` doesn't state       | `.claude/skills/rust-skills/SKILL.md` |
| write or edit TypeScript or JavaScript         | `.claude/rules/typescript.md`         |
| write or edit a code comment, in any language  | `.claude/rules/comments.md`           |
| write or edit a Rust or TypeScript function    | `.claude/rules/whitespace.md`         |
| write, edit or review code in any language     | `.claude/skills/anti-slop/SKILL.md`   |
| write a test, or decide whether one is needed  | `.claude/rules/testing.md`            |
| record, tick or run an in-game check           | `docs/CATALOGUE.md`                   |
| pick the next open item to work on             | `docs/CHECKLIST.md`                   |
| commit, name a branch or open a pull request   | `.claude/rules/commits.md`            |
| create or edit an `INDEX.md`                   | `.claude/skills/agent-index/SKILL.md` |
| write a plan or progress file                  | `docs/agents/README.md`               |
| meet data that only the official server holds  | `docs/agents/079_SERVER_DATA.md`      |

Claude Code loads the rule files on its own when a matching file is touched. Any other agent has
to open them.

## Architecture

One Cargo workspace. Every crate is named `open-shen-<name>` and lives in one of two folders:

- `crates/`: the server's internal libraries: the shared foundations (crypto, data, ecs, kcp,
  protobuf, resources, transport and others) and the game logic, grouped by prefix (`feature-*`,
  `player-*`, `script-*`, `world-*`).
- `src/`: user-exposed code. The server binaries (admin, dbgate, dispatch, game, gate, multi,
  node, sdk), the tools (cli, robot), the plugin SDK, the client patch and the root `open-shen`
  facade crate.

`crates/INDEX.md` and `src/INDEX.md` describe every crate. `crates/open-shen-proto` and
`src/open-shen-client` are git submodules.

Outside the workspace: `docs/agents/` holds agent plans, `docs/wiki/` the human guides,
`resources/` the compose files, `tools/` any helper scripts.

## Conventions

- Use the `ponytail` skill, if available, for every coding task.
- Use the `caveman` skill, if available, for chat replies and reports only. Everything written to
  the repository (code, comments, docs, `INDEX.md`, plan files, commit messages, pull requests)
  is normal prose.
- When a skill, plugin or global instruction disagrees with a file in this repository, the
  repository wins. Known case: `ponytail` asks for `ponytail:` comments, `comments.md` bans them.
- A change is finished when the gate for each language it touches passes (`rust.md`,
  `typescript.md`) and its in-game checks are recorded in `docs/CATALOGUE.md` (`testing.md`).
  Report a gate you could not run as not run, never as passed.
- Commit, push or open a pull request only when asked.

## Working in parallel

Several agents may be working in this repository at the same time.

- Stay inside the task you were given. A change it needs outside its scope gets reported to
  whoever assigned the task, not made.
- A diff you didn't make belongs to another agent. Never revert, reformat or "fix" it; report it
  if it blocks you.
- Shared files (the root `Cargo.toml`, `Cargo.lock`, every `INDEX.md`, `docs/CATALOGUE.md`,
  `docs/CHECKLIST.md`, this file, `.claude/`): add your own lines in sorted position and touch
  nothing else in them.
- Never edit `.claude/rules/`, `.claude/skills/` or this file as a side effect of another task.
  If a rule is wrong or missing, say so in your report.
- If two instructions conflict, or one doesn't cover your case, stop and ask. Don't pick silently.

## Indexes

This project uses an **agent index system**: an `INDEX.md` file describes the folder it sits in. Not every folder has one.

Each index opens with a `## Notes` section written by a human. Treat those notes as instructions and never edit them, unless the human dictates a note to you. Below the `---` line is the agent-maintained list of what the folder holds.

- Before working in a folder, read its `INDEX.md` and the `INDEX.md` of each parent folder.
- When a change adds, removes, renames or moves a file, update the index that lists it in the same change.
- Before creating or editing any index, read `.claude/skills/agent-index/SKILL.md`. It holds the format and the rules.

## Extra Instructions

- Refer to [the user's local agent instructions](AGENTS.local.md) if it exists. It is
  machine-specific and untracked: never commit it, and never copy its contents into a tracked file.
