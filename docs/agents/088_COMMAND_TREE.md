# Human - Command system refactor, part 1

I do not know how commands are currently handled in Open Shen. I do know that currently, they are a mess. You are responsible with part 1 of this refactor, which involves indexing where commands currently are, and designing and potentially implementing a Minecraft `brigader`-like command system. The reason for doing this is being able to send a tree to clients like `open-shen-tools`'s GM UI to have proper autocompletion for commands. As part of having a `brigader`-like command handling system, there would be proper error handling, and proper argument handling/processing. This would allow for rich command handling, and a better user experience overall.

This should also work in the console. This means you'll need to somehow plan out autocomplete in the server's terminal when running it with an appropriate tty/terminal/etc. You'll also need to improve the targeting system to be universal, and likely the permission system too.

Also, currently, your `/help` command is not very helpful. It needs to be broken into pages, and it needs to have color. This command refactor will also include changing the command feedback of info and errors to include things like color, be less agent-like (use /kobe-voice and it's wiki documentation skills), and other user-friendlyness changes.

Start planning. If you have any open questions, bank them for me to answer later. Do as much planning as you can.

---

# Agent - Command tree

Status: rewritten to match the human's decisions of 2026-12-08 (§6). Part 1 is the full
migration; there is no thin tree. The questions those decisions leave open are in §7. Every phase
is merged: on `main` with the closing wave's fixes, C6 and the message voice pass, and G on
`open-shen-tools` main (Progress). Open are only the in-game checks still waiting or blocked.

The plan in one paragraph: commands get a typed tree (literals, typed arguments, named
parameters, required permission nodes) held in a new pure crate, `open-shen-commands`, and a
second crate, `open-shen-command-dispatch`, sends what it parses through the router, fans it out
and audits it (§2.1). Each command is defined in the crate its body lives in and registered
through the ECS plugin pipeline. Part 1 moves all 69 commands onto the tree and onto typed
`Args`, deletes the hand parsers, replaces every grammar quirk with a clean form and rewrites
every handler message in the wiki's register; no release ships with the tree and the old parsers
side by side. The target is a positional `player` argument (`@s`, `@<uid>`, `@a`, `@w`, a uid or
an online nickname) with fan-out. Every subcommand has its own required grant, and stored grants
are migrated once. Replies are styled text with one Genshin-like palette, rendered as ANSI on the
terminal, Unity rich text in chat and spans in GM talk. The terminal gets a `rustyline` editor
with completion; GM talk's `hello`, node's `CommandInfo` and the admin API carry the tree; the CLI
renders styled replies and gains a completing `shell`; `docs/wiki/COMMANDS.md` is generated from
the tree. Completion of world-state values (owned avatars, entities, loaded groups, running
quests) is the only part left for later.

## 1. Where commands live today

Everything below is on `main` at `b8c5e26dd`. Line numbers drift; the names do not.

### 1.1 The game's console module (`src/open-shen-game/src/console/`, 14.1k lines)

| File | Lines | What it holds |
|---|---|---|
| `mod.rs` | 86 | `CommandSpec` (name, aliases, usage string, summary, node, `TargetRule`, `SpecKind`), `SpecKind` (`Op`, `Custom`, `Local`, `Builtin`, `Account`), the fn-pointer types, `Builtin` (`Help`, `Target`), the `Commands` world resource |
| `registry.rs` | 354 | `CommandRegistry` (lookup by name or alias in any case, `custom` by canonical name only, `visible_to`), build checks: names `[a-z0-9_-]`, punctuation aliases, nodes at most 56 bytes so `-<node>.others` fits in 64 |
| `args.rs` | 624 | `tokenize` (whitespace, `"..."`, `\"`), `ArgReader` (`u32`, `i64`, `f32`, `opt_u32` with range, `word`, `id` with pack names, `quest`, `flag`, `option_u32`, `rest`, `finish`), `ArgError` |
| `commands/mod.rs` | 4533 | `stock()`: 69 specs (47 always, 22 feature-gated) and most parsers and custom executors |
| `commands/combat.rs` | 1289 | `kill`, `killall`, `energy`, `hp`, `serverbuff` |
| `commands/scene.rs` | 736 | `suite`, `dynamicgroup`, `group`, `worktop`, `leveltag`, `dungeon`, `dungeonteam`, `randtask` |
| `commands/time.rs` | 166 | `time set|shift|reset`, a hand-written duration scanner |
| `exec.rs` | 2072 | `exec`: one `AdminOp` on a player entity; `ExecError` to `AdminError` |
| `frontend/mod.rs` | 865 | `run_line` (the shared line path), `required` (`.others`), `render` (`ok`, lines, `error: ...`), `help`, `target` |
| `frontend/stdin.rs` | 106 | `run_stdin`: a plain thread reading `stdin().lines()`, replies through `println!` |
| `frontend/chat.rs` | 567 | Server contact (uid 99) in private chat: one worker per login, `TargetMemory`, `split_reply` (500 chars, 10 messages) |
| `frontend/gm_talk.rs` | 1302 | `GmTalkReq` JSON ops for the GM UI: `hello` (flat command list), `run`, `avatars`, `items`, `quests` |
| `frontend/serve.rs` | 427 | `R.game.{id}.admin.command`, `R.game.{id}.admin.run`, announce, the 30 s remote table refresh |
| `handle.rs` | 619 | `Console`: the one path every frontend awaits; audit rows for refusals and `Local` specs |
| `remote.rs` | 349 | `RemoteCommands` from node's `ListCommandsRsp`, `CommandInfo` conversions |

Executors outside the module: `coop/leave.rs` (`mpblock`), `seam/exploration/fishing.rs`
(`fishing`), `seam/activity/fungus_training.rs` (`fungustrain`), `seam/activity/vintage.rs`
(`vintage`), `seam/activity/winter_camp.rs` (`wintercamp`).

`GameBuilder::command` (`builder.rs`) appends specs after `stock()`; nothing outside tests calls
it today.

### 1.2 The path of one line (`frontend/mod.rs` `run_line`)

1. `tokenize`. An unclosed quote is `Invalid` with no usage.
2. `split`: a leading `/` or `!` is dropped; an empty line answers "type help for the commands".
3. Look the name up locally, then in node's remote table (refreshed every 30 s, and on an
   unknown name at most every 5 s).
4. Builtins (`help`, `target`) answer here, before target and permission checks.
5. Target: the first `@<digits>` anywhere in the args, else the remembered target, else the
   caller's own uid. For `TargetRule::None` an `@uid` stays an ordinary argument. A targeted
   command left with no target answers `missing @uid`.
6. A bad local or remote node answers `command X has the bad permission node Y`.
7. Permission: the spec's node, plus `<node>.others` when the target is not the caller. A
   console or token caller always counts as "others".
8. Parse. `Op`, `Local` and `Account` specs get an `ArgReader` and `finish()`. `Custom` specs and
   every remote command travel as raw words in `CustomOp { name, args }` and are parsed on the
   target's game, inside the world, by hand.
9. Flag permission (`quest accept --force` needs `command.quest.force`), known only after parse.
10. Route through `AdminRouter`, which locates the player's game and sends `AdminCommandReq`.

`Console::outcome` (`handle.rs`) maps the result: `Invalid` becomes
`BadArgument("{error}; usage: {usage}")`, `Unknown` becomes `"{name}; type help"`, `Denied`
writes an audit row, and `render` prints `ok`, the lines, or `error: {AdminError}`.

### 1.3 Outside the game

- **Node** (`src/open-shen-node`, `crates/open-shen-transport/proto/node.proto`): each game
  reports every spec as `CommandInfo { name, aliases, usage, node, target, stock }` in
  `RegisterServerReq`; `ListCommandsRsp` merges the region's non-stock commands. On a conflict
  node keeps the lowest game's `CommandInfo` and only warns. No summary and no argument
  structure cross the node.
- **Admin API** (`crates/open-shen-admin-api/proto/admin_api.proto`): `RunCommand { region,
  target_uid, line }` returns `OpReply { repeated string output }`. No list or completion RPC.
- **CLI** (`src/open-shen-cli`): `run --uid <uid> -- <words...>`, re-quoted by `quote()`. The
  test that pins it to the game's tokenizer (`a_cli_run_line_splits_back_into_its_words`) lives
  in the game's `console/args.rs`; the CLI only refers to it.
- **Router** (`crates/open-shen-transport/src/admin/`): `router.rs` routes `run` lines to the
  target's game or the lowest game that registered the name, and checks no permission.
  `nodes.rs` holds `op_node`, `flag_node` and `required_nodes`; only the admin API service's
  `run_op` (`src/open-shen-admin/src/service/mod.rs`) calls `required_nodes`. Its `.others` is a
  second, slightly different copy of the rule: it applies only to `command.*` nodes and never to
  the untargeted ops `OnlineCount`, `Announce`, `QuestReport` and `Clock`.
- **GM UI** (`open-shen-tools`, GPUI Kit): `hello` gives it `{name, aliases, usage, summary,
  allowed}` for the local registry only. Its console has history and a click-to-insert list,
  no completion. Other pages hard-code lines: `give {id} {count}`, `avatar add|level`, `talent
  unlock`, `team set`, `quest accept|finish|clear|finish-parent`.
- **Audit**: router rows name a routed custom command only as `custom`, so its name and
  arguments are lost; `admin.run` lines write two rows. `Invalid`, `Unknown`, `help` and
  `target` write no row from the in-game frontends; over `admin.run` they still get the router's
  single `run <name>` row.

### 1.4 What is wrong with it

- **69 hand parsers, about 50 of them ad hoc.** Literals are mostly exact-case in `Op` parsers
  and case-insensitive in `Custom` ones. Exceptions: `time` (`Op`) lowercases its verb
  (`commands/time.rs:14`); `openstate all|reset` and `fishing cast` compare exactly. Most custom
  parsers answer every mistake with the whole usage string; the `ArgReader` ones give precise
  errors. Usage strings and parsers drift apart (`HP_USAGE` says `hp <percent from 1 to 100>`,
  the spec says `hp <percent>`).
- **No structure leaves the process.** Usage strings are the only description, so no client can
  complete, and remote commands get no usage under a parse error.
- **Errors double up.** A custom usage error prints `error: usage: ...`; an `Op` one prints
  `error: <what>; usage: <usage>`. Retcodes print three ways.
- **Targeting is one uid per call.** There is no self, everyone, or world selector; `target` is
  not permission-gated and checks nothing; `TargetRule::Player` and `Online` behave the same in
  the line path.
- **Permissions are one node per command.** A moderator cannot be given `quest accept` without
  `quest clear`. The target game re-checks nothing; the router trusts the frontend.
- **`help` is one unpaged wall of `usage  summary` lines** in registration order, with no color,
  and the "other nodes" section at the end.
- **The console has no line editing.** Logs and replies share stdout with no coordination, so a
  prompt would be overwritten.
- **Names resolve in the wrong place.** A custom command's names are looked up inside the target
  world, which never learns the caller's language, so `avatar` and `talent` take English only.

Appendix A lists every command with its grammar and source location.

## 2. Design

### 2.1 Code layout

Two new crates (human, 2026-12-08):

- `crates/open-shen-commands`, pure: the tree, the primitive argument types, the `Lookup` trait,
  the parser, suggestions, usage, help, styled text and its renderers, the flat wire form, the
  registry and the line path. It depends on `open-shen-types` (permission nodes and sets), `serde`
  and `strsim`, and on nothing with ECS, transport or async in it, so node, the admin service and
  the CLI can use it without pulling in a game.
- `crates/open-shen-command-dispatch`, on top of `open-shen-commands` and `open-shen-transport`:
  everything that happens after a line parses. It expands multi-player targets, sends each call
  through `AdminRouter`, fans out, runs account calls, folds the replies and puts the raw and the
  canonical line on every request it routes. It names no game and is generic over the handler
  `H`: what needs the game goes through hook traits the game implements and passes in when it
  builds the dispatcher. The hooks send a routed call, run a `Local` handler against the game's
  `RuntimeEnv` (`src/open-shen-game/src/runtime/directory.rs:128`), make an account call and
  resolve players. The caller's language travels as a plain language code; the game's hooks map
  it to `open_shen_resources::Lang`, so the crate never depends on `open-shen-resources`.

`open-shen-commands`:

| Module | Holds |
|---|---|
| `tree.rs` | `CommandTree<H>`, `Node`, `NodeId`, the builder |
| `arg.rs` | `ArgType`, `ArgValue`, per-type parse, suggest and wire description |
| `named.rs` | named parameters: the prefix, `=` and full-name forms (§2.4) |
| `player.rs` | the `player` argument: `PlayerSpec` and its grammar, the `Players` trait (`online(prefix)`, `known(uid)`); expanding `@a`, `@w` and nicknames is the dispatcher's (§2.6) |
| `lookup.rs` | the `Lookup` trait for domain arguments, `LookupKey`, `LookupCx` (§2.3) |
| `reader.rs` | `Reader`: words with byte spans over the original line and a quoted bit, the existing quoting grammar |
| `parse.rs` | `Context`, the method `CommandTree::parse(line, ctx) -> Result<Parsed, ParseError>` |
| `args.rs` | `Args`: typed access to parsed values by argument name |
| `error.rs` | `ParseError { kind, span }`, `Failure` for executors |
| `suggest.rs` | the method `CommandRegistry::suggest(line, cursor, ctx) -> Suggestions` |
| `usage.rs` | usage lines generated from the tree |
| `text.rs` | `Text`, `Span`, `Style`, `Reply`, the builder methods and the `text!` macro |
| `render.rs` | the palette and the `Ansi`, `Plain`, `UnityRich` and `Spans` renderers |
| `help.rs` | the paged help |
| `wire.rs` | the flat, serialisable form of a tree (`FlatTree`), serde for GM talk; `into_tree` runs every registry check and refuses a tree over `MAX_NODES` (1024) or `MAX_DEPTH` (32) |
| `registry.rs` | `CommandRegistry<H>`: names, aliases, node checks |
| `line.rs` | the line path: words, the command, the permission check on the parsed path, `help` and `target`; returns a `Dispatch<H>` or a reply and names no router; `target <nickname>` returns a dispatch that resolves, then remembers |
| `doc.rs` | the Markdown command reference (§2.15) |

`open-shen-command-dispatch`:

| Module | Holds |
|---|---|
| `dispatch.rs` | `Dispatcher` (today's `Console`, `handle.rs`): one `Dispatch` in, one `Reply` out |
| `expand.rs` | `@a`, `@w` and nicknames to uids, through node and the hosting game (§2.6); the `.others` and `command.selector.many` checks, which need the expanded uids |
| `fan_out.rs` | at most 8 calls in flight, per-call deadlines, folded replies |
| `outcome.rs` | router results and `AdminError` to a `Reply` (today's `render`) |
| `audit.rs` | the raw and canonical line on each routed request; rows for refusals and `Local` calls, which never reach the router (§2.16) |
| `remote.rs` | other games' command trees from node, refreshed as today's `RemoteCommands` is |
| `hook.rs` | the hook traits the game implements: routed send, `Local` runner, account call, player resolver |

The trees are generic over their handler, `CommandTree<H>`: the core never names a world, an op
or a process, and each user picks its own `H`. A tree decoded from the wire is `CommandTree<()>`.

| Crate | Uses the crates for |
|---|---|
| `open-shen-ecs` | `Registrar::command` and `WorldCommand`, the handler type a plugin's command runs with (below) |
| feature, world and player crates | their own commands in a `commands/` module, registered from their plugin |
| `open-shen-game` | `commands/`: the handler enum, the `Lookup` over the pack, quests and the online table, the dispatch hooks, the stock, local, account and builtin commands and every command no lower crate can hold. `console.rs`, `chat.rs`, `gm_talk.rs`: the three frontends. `admin/`: the op executor and the admin subjects |
| `open-shen-transport` | proto conversions of flat trees and styled lines; the additive fields of §2.12 |
| `open-shen-node` | storing and merging every game's command trees; the online nickname table |
| `open-shen-admin` | styled replies, `ListCommands`, `SuggestCommand`, a line checked before it is routed (§2.14) |
| `open-shen-cli` | ANSI rendering of styled replies, a completing `shell` |

**Where commands live:** every crate that defines commands holds them in a `commands/` folder
module, one file per command or group of related commands, with `commands.rs` while a crate has
fewer than three such files.

**`console` is the terminal** (human, 2026-12-08): the stdin reader and the line editor, and
nothing else (question 43). Phase R has landed this split on `refactor/game-split-console`, with
no behaviour change. A module is a single file until it holds three related files, then a folder
(the folder rule), so `console.rs`, `chat.rs` and `gm_talk.rs` are single files and `admin/` is a
folder. The spec types stay in `commands/mod.rs`, and the pieces bound for the new crates are
parked in `commands/` until the phase that moves them:

| Before R (`console/`) | After R (game) | Final home |
|---|---|---|
| `mod.rs` | `commands/mod.rs` | `CommandSpec` and `TargetRule` to `open-shen-commands` as `CommandDef`; `SpecKind` becomes the game's `Handler` |
| `registry.rs` | `commands/registry.rs` | `open-shen-commands` `registry.rs` (`CommandRegistry<H>`) |
| `args.rs` `tokenize` | `commands/args.rs` | `open-shen-commands` `reader.rs`, with the CLI round-trip test |
| `args.rs` `ArgReader`, `Names` | `commands/args.rs` | deleted by C6 |
| `frontend/mod.rs` `run_line`, `required` | `commands/line.rs` | `open-shen-commands` `line.rs` |
| `frontend/mod.rs` `render` | `commands/line.rs` | `open-shen-command-dispatch` `outcome.rs` |
| `handle.rs` | `commands/handle.rs` | `open-shen-command-dispatch` `dispatch.rs` and `audit.rs`; the `RuntimeEnv` part to the game's hooks (C0) |
| `remote.rs` | `commands/remote.rs` | the table to `open-shen-command-dispatch` `remote.rs`; the `CommandInfo` conversions to `open-shen-transport` |
| `commands/*` | `commands/` | each command to the crate its batch picks (below) |
| `exec.rs` | `admin/exec.rs` | stays: runs an `AdminOp` on a player, for commands and `RunOp` alike |
| `frontend/serve.rs` | `admin/serve.rs` | stays: the game's admin subjects |
| `frontend/chat.rs` | `chat.rs` | stays: the Server contact frontend |
| `frontend/gm_talk.rs` | `gm_talk.rs` | stays: the GM UI frontend; a folder once `feat/gm-quest-book` adds `book.rs` |
| `frontend/stdin.rs` | `console.rs` | stays: the terminal frontend, joined by the line editor in phase F |

The `[game.console]` config section keeps its name and keys, though `chat` now configures
`chat.rs`, so existing configs keep loading (question 44).

**Registration pipeline** (question 38):

- `open_shen_ecs::Registrar` (`crates/open-shen-ecs/src/plugin.rs:125`) gains `command(&mut self,
  command: WorldCommand)`, beside `on_request` and `on_event`. A plugin's `build` registers its
  commands with its systems, and `Registry` keeps them.
- `GameBuilder::assemble` merges them with the game's own stock commands (`GameBuilder::command`
  was removed in C6) into one `CommandRegistry`, which checks names, aliases, nodes and named parameters once.
- A command registered by a plugin exists only when its plugin does. The `#[cfg(feature)]` blocks
  in `stock()` go away as their commands move, and `GameBuilder::without(plugin)` drops its
  commands too.
- `WorldCommand` is `CommandDef<WorldExec>`, with `WorldExec = fn(&mut World, Entity, &Args) ->
  Result<Reply, Failure>`. `open-shen-ecs` gains a dependency on `open-shen-commands`, which is
  pure.
- `Op`, `Local`, `Account` and `Builtin` commands stay in the game's `commands/`: they need
  `AdminOp`, the router or `RuntimeEnv`, which only the game has (question 40).
- In part 1 each command moves in the batch that migrates it (question 39), to the lowest crate
  that already depends on everything its body uses; when no such crate exists it stays in the
  game's `commands/`. No batch adds a dependency to make a move fit: `combat.rs` imports
  `open-shen-world-gadget` and `open-shen-world-group`, which both depend on
  `open-shen-world-combat`, so it cannot go there and stays in the game unless such a crate
  exists. A body that reaches into the game (`crate::seam`, `crate::coop`, `crate::multi`) stays
  in the game. Each batch's report names every command's destination. `Registrar::command` lands
  with C1.
- Commands that stay in the game are still registered with the plugins they need (closing wave):
  the combat, scene and feature commands are gated on their plugins in the seam, and `gacha` is
  added in `GameBuilder::assemble` only when the gacha plugin is present, so a left-out plugin
  takes its commands with it.

### 2.2 The tree

```rust
/// One command: node 0 is its literal, and every child sits after its parent.
pub struct CommandTree<H> {
    nodes: Vec<Node>,
    runs: Vec<H>,
    target: TargetRule,
}

pub enum TargetRule {
    None,
    Player,
    Online,
}

pub struct Node {
    pub kind: NodeKind,
    pub children: Vec<NodeId>,
    /// Set when a line may end here.
    pub run: Option<RunId>,
    /// The grant a line through here needs; the deepest one on the path replaces the others.
    pub permission: Option<PermissionNode>,
    /// A grant needed on top of the path's own, such as `command.quest.force`.
    pub requires: Option<PermissionNode>,
    /// In scope here and in every descendant, after the positional words.
    pub named: Vec<NamedParam>,
    pub summary: Box<str>,
}

pub enum NodeKind {
    Literal { name: Box<str>, aliases: Vec<Box<str>> },
    Argument { name: Box<str>, ty: ArgType },
}

pub struct NamedParam {
    /// `lv` in `lv90`.
    pub prefix: Box<str>,
    /// `level` in `level=90`, and the name `Args` reads it by.
    pub name: Box<str>,
    pub ty: ArgType,
    /// A grant needed on top of the path's own when the line gives this parameter.
    pub requires: Option<PermissionNode>,
    pub summary: Box<str>,
}
```

- Each command is its own tree; the registry holds them by name. The registry requires a
  `player()` slot exactly when the target rule is not `None`, and in a targeted tree every
  runnable node needs one on its path; `legacy` trees are exempt.

- The tree is plain data. A tree decoded from GM talk or node is the same type as one the game
  built, minus executors. `RunId` indexes the tree's handlers; a remote tree's `RunId`s mean
  "route it".
- Optional arguments follow Brigadier: `give <player> <item> [count]` is `give -> player -> item
  (runs) -> count (runs)`. The builder's `.optional(arg)` writes both.
- No `redirect`. Aliases sit on the literal; nothing needs a jump into another subtree.
- Literals match in any case; completion inserts them in lowercase (question 19).
- There are no flags. What used to be one is now a positional optional chain or a named
  parameter (§2.4).
- **Named parameters** (Grasscutter-style, question 20) are declared on a node and are in scope
  there and below. Each has a short prefix and a full name and takes exactly one value of its
  `ArgType`. They come after the positional arguments, in any order, and `lv90`, `lv=90` and
  `level=90` all work and mix in one line. The registry rejects two parameters in one scope when
  one's prefix is a prefix of the other's, a parameter on a node whose path ends in `Greedy`, and
  a parameter whose prefix followed by a digit is a word of a positional sibling's `Choice`.
- **The target** is an argument of type `Player`, placed after the command's subcommand literals
  (question 2). Each command's builder puts it where its grammar needs it, and literals that pick
  a value may follow it: `kill <player> self`, `gcg hp <player> char <id> <hp>`, `quest accept
  <player> <quest> [force]`. The registry only checks that a path holds at most one `Player`
  argument. The `target` builtin is `target <player> | target off`.
- **A node's permission is a required grant.** A line needs the deepest permission on the path
  it took, plus `.others` and `command.selector.many` when its target calls for them (§2.7).

Builder, as a command file reads it:

```rust
pub(super) fn give() -> CommandDef<Handler> {
    command("give", "command.give")
        .alias("g")
        .summary("Give an item to a player.")
        .target(TargetRule::Player)
        .then(
            player().then(
                arg("item", ArgType::lookup(LookupKey::Item))
                    .optional(arg("count", ArgType::int(1, 1_000_000)))
                    .runs(Handler::Op(give_op)),
            ),
        )
}
```

`give` has no subcommands, so the player comes right after the name: `give <player> <item>
[count]`. Named parameters read like this on `spawn`, whose old count, level and `--ahead` become
`x`, `lv` and `ah`:

```rust
literal("monster").then(
    player().then(
        arg("monster", ArgType::lookup(LookupKey::Monster))
            .optional(arg("affixes", ArgType::repeat(ArgType::lookup(LookupKey::MonsterAffix), 1)))
            .named("x", "count", ArgType::int(1, 50))
            .named("lv", "level", ArgType::int(1, 200))
            .named("ah", "ahead", ArgType::int(0, 100))
            .runs(Handler::Op(spawn_monster_op)),
    ),
)
```

### 2.3 Argument types

Each type parses one word unless noted, suggests completions, and describes itself for the wire.

| `ArgType` | Parses | Suggests | Replaces |
|---|---|---|---|
| `Int { min, max }` | `i64` in range | the range as a hint | `u32`, `i64`, `opt_u32`, every `within` and ad-hoc range |
| `Float { min, max }` | finite `f32` | nothing | `f32` |
| `Word { hint }` | any word; the hint is its usage, e.g. `<H[:M]>` | the hint | `word`, and every structured shape but durations (Appendix B.3) |
| `Duration { min, max }` | whole seconds: bare (`90`) or `d`, `h`, `m`, `s` groups in that order, each once, any case, no sign (`1h30m`) | the range as a hint | the `time shift` scanner, the bare seconds of `mpblock`, `chatban` and `announce` |
| `Choice(ChoiceSource)` | one of a static or generated name list, optional prefix, any case | the names | `on\|off`, gcg level types, dice, `PlayerProp`, `ClimateType`, `EventType`, proto enums |
| `Lookup(LookupKey)` | a decimal id or a name, resolved by the `Lookup` the frontend passes in | names by prefix, with ids | `ArgReader::id`, `ArgReader::quest`, every table id |
| `Player` | `@s`, `@<uid>`, `@a`, `@w`, a uid, an online nickname (§2.6) | `@s`, `@a`, `@w`, online nicknames | the line-level `@uid` and the `target` builtin's argument |
| `Greedy { max_chars }` | the rest of the line, joined by one space | nothing | `rest` (announce text) |
| `Repeat(Box<ArgType>, min)` | every remaining positional word | the element's | lockpoint, team set, dailytask set, dice, affixes |

`Duration` is a wire type of its own (`duration` in JSON, `CommandDurationArg` in the transport
proto, field 9 of the argument type), an accepted deviation from the "`Word` with a hint" of
Appendix B.3 (closing wave). `time shift` reads its magnitude with the same parser and takes its
own sign. A game older than the type cannot read it (§2.12). `Position` and `Location`, which
read one to four words, are wire types the same way (§2.17).

Every type but `Lookup` and `Player` is a primitive the core owns. `Lookup` is the domain type
(question 42), and Appendix B lists every key with its table:

```rust
pub trait Lookup {
    fn resolve(&self, key: LookupKey, word: &str, cx: &LookupCx<'_>) -> Resolved;
    fn suggest(&self, key: LookupKey, prefix: &str, cx: &LookupCx<'_>) -> Vec<Candidate>;
}

pub struct LookupCx<'a> {
    /// The line's target as typed, before any expansion.
    pub target: Option<&'a PlayerSpec>,
    /// Every argument parsed before this one.
    pub parsed: &'a Args,
}

pub enum Resolved {
    One(u32),
    /// A row keyed by name, such as a group variable or a drop tag.
    Word(Box<str>),
    Many(Vec<Candidate>),
    /// Nothing matched; `closest` feeds "Did you mean Mora (202)?".
    None { closest: Vec<Candidate> },
}

pub struct Candidate {
    pub id: u32,
    pub name: Box<str>,
    /// What tells two equal names apart: rarity, code name or type.
    pub detail: Box<str>,
}
```

- The game implements `Lookup` over `ResourcePack` (every `NameKind`, the new kinds and the code
  names of Appendix B), the quest data and node's online table, built per call for the caller's
  language. A name that fails in the caller's language is tried in English, as display already
  falls back (`gm_talk.rs:628-632`). The core never depends on `open-shen-resources`.
- Because `LookupCx` carries the target and the parsed arguments, dependent lookups (`point`
  after `scene`, `suite` after `group`, a GCG level after its level type) need no wire change, and
  neither will world-state completion later.
- A decimal word is checked against the key's table, so `give 999999` fails at parse time with
  the table named in plain words. A key the command exists to bypass (`group droptag`'s tags) is
  marked unchecked in the builder.
- An ambiguous name is an error listing the candidates with their ids and detail, as many as fit
  one chat message, then "and N more; type the id": `"Traveler" names 4 avatars: Traveler (male)
  (10000005), Traveler (female) (10000007), ...`. Hand-written aliases in the pack's names map
  settle the common cases (`Traveler (male)`).
- Tab completion of a name inserts the quoted name when the name is unique, else the id with the
  name as the hint (question 17, settled 52).
- The game's `Lookup` is built in C0. The admin service, which has no pack, checks a line
  structurally: a `Lookup` that accepts any word for any key (§2.14).
- A key a newer game sends that this build does not know decodes as `LookupKey::Unknown`, which
  accepts any word. Re-flattening writes it as `unknown`, so its hash changes: node and the
  dispatcher hash and forward a remote tree as received, never re-flattened (W2).
- Players are not a `Lookup` key. The `Players` trait (`online(prefix)`, `known(uid)`) answers
  completion and whether a bare number or nickname names a player; `@0` is refused, and `@a` and
  `@w` are completed only for holders of `command.selector.many`. Expanding `@a`, `@w` and
  nicknames to uids is the dispatcher's (§2.6, phase T).
- World-state values (owned avatars, entities, loaded groups, running quests) parse as their id
  type on the frontend; the target game validates them in the handler with a precise error. Their
  completion is a later part.

Unions in one slot are literal siblings of an argument (`kill <player> self|<entity>|config
<id>`). Semantic unions stay in the handler (`worktop <config_id|entity_id>` is one `Int`; the
entity category decides).

`ArgValue` is the matching enum; `Args` reads it by name (`args.u32("count")`, `args.id("item")`,
`args.ids("avatars")`, `args.has("force")`). Every getter returns `Result<_, Failure>` with an
internal kind and is used with `?`; none panics, since a panic inside a `World` handler takes the
whole world down (`runtime/directory.rs` re-raises it with `resume_unwind`).

### 2.4 Parsing

- `Reader` keeps the existing quoting grammar byte for byte, so the CLI's `quote()` and the
  pinned test stay valid. Every word carries its byte span in the original line and whether it
  was quoted.
- There is no flag pass and no selector pass. Every word is positional until the walk stops, and
  the target is only ever found in its slot.
- **The walk.** From the root, at each node try literal children first (any case); when one
  matches, arguments are not tried (Brigadier's rule). Otherwise try argument children in
  registration order and keep every path that reaches the end of the line on an executable node.
  The first such path wins.
- **The target slot.** With no remembered target the `Player` argument is required, for players
  in chat too. With one, the slot may be left out, and the walk tries both readings: the slot
  left out, and the slot filled by the typed word. When one reading parses, it is used. When both
  parse, the line is refused with an error naming both readings and asking for `@<uid>` or `@s`
  (settled 45, §7). So `mail 100000002 Hello Body` and `tp 100000002 1 2 3` with a remembered
  target are refused, never sent to the wrong player. (`mail 100000002 Hello` is not ambiguous: read
  with a typed target it lacks a body, so only the left-out reading parses.)
- **What counts as a player.** `@s`, `@<uid>`, `@a` and `@w` always do. A bare number or a
  nickname is a player only when the player resolver says it is a known player. The resolver is a
  hook the frontend passes in beside `Lookup` (C0), answering from a cached copy of node's online
  table, since a parse cannot wait on an RPC.
- **Target supplied.** A target game re-parses the canonical line with the target already given
  as the request's uid, so the parse has a mode in which the `Player` slot is filled from outside
  and absent from the words.
- **Named parameters.** A word that parses as one of the command's declared named parameters
  ends a `Repeat`, `Greedy` or `Word` run: the first unquoted word of the shape `<name>=<value>`,
  `<prefix>=<value>` or `<prefix><digit>...` for a parameter in scope stops the run, and that
  word and every word after it must be named parameters. So `mail @s Hi Body 202:10 limit=1`
  ends the attachments at `limit=1`, and `spawn monster @s <monster> <affix> x5 lv90` ends the
  affixes at `x5`. Names and prefixes match in any case. An unknown parameter is an error listing
  the ones in scope; a repeated one is an error naming both words. A quoted word is never a named
  parameter.
- With no complete path, the error is the one at the furthest position. At equal positions the
  expectations merge: `Expected self, config, gadget or an entity id.`

Clean forms replace every quirk outright (question 20); the old forms stop parsing:

| Today | Part 1 |
|---|---|
| `quest accept <quest> [--force]` | `quest accept <player> <quest> [force]`, `force` a literal with its own node (the old usage string also offered it on `finish`, but the parser refused it there) |
| `quest-report --live [--json] [--main <id>]` | `quest-report live [json]` with the named `main` (`m35104`, `main=35104`) |
| `spawn monster <id> [count [level [affix...]]]`, `--ahead <n>` | `spawn monster <player> <monster> [affix...]` with `x`/`count`, `lv`/`level`, `ah`/`ahead` |
| `spawn gadget <id> [count]` | `spawn gadget <player> <gadget>` with `x`/`count` |
| `mail ... --item-limit-type <n>` | the named `limit` taking an `ItemLimitType` name |
| `actdungeon irodori <level> [--hard] [card...]` | `actdungeon irodori <player> <level> [hard] [card...]` |
| `openstate all\|reset`, `fishing cast` exact-case | any case, as every literal |
| `home`, `gallery` id before verb; `grouplink` ownership before parse | the tree parses first, the handler checks after |
| `gcg hp <char_id\|card_guid> <hp>` | `gcg hp <player> char <id> <hp> [opponent]` and `gcg hp <player> card <guid> <hp>` |
| `weather` usage lists 7 climates | a `Choice` over every `ClimateType` but `NONE` |
| `avatar`, `talent` resolve English only | the frontend resolves in the caller's language and sends the id |

`killall ... force`, `grouplink unregister <id> force` and `sceneplay battle <play> 1|2|3|4
<progress>` are already literals and keep their shape, with the target added.

`gcg hp` sends its form to multi as `GcgGmHp.lookup = 3`, the enum `GcgGmHpLookup`
(`multi.proto`): `card` is `GUID`; `char` is `ID`, the player's own side, falling back to the
opponent's only when the player fields no copy, and a defeated own copy is a `Defeated` error;
`char ... opponent` is `OPPONENT_ID`. Zero, `GUID_OR_ID`, keeps the old guid-then-id reading for
an older game, and multi refuses a value it does not know.

### 2.5 Executors

The migration replaces `SpecKind` with a handler enum in the game's `commands/`, the `H` of the
game's tree:

```rust
pub enum Handler {
    /// Builds a stock op the router sends wherever its owner is.
    Op(fn(&Args) -> Result<AdminOp, Failure>),
    /// Runs on the target's world; the canonical args travel as `CustomOp`.
    World(WorldExec),
    /// Runs on this process with no target, through the game's `Local` runner hook.
    Local(fn(&RuntimeEnv, Args) -> Result<Reply, Failure>),
    /// An account call through the router, the caller's set as `held`.
    Account(fn(&Args) -> Result<AccountCall, Failure>),
    Builtin(Builtin),
}
```

- Every existing kind maps one to one; `Custom` becomes `World`, the same `WorldExec` a plugin
  registers. `Failure` is a `Text` plus a `FailureKind` (`Refused`, `NotFound`, `Invalid`), so the
  router's `AdminError` codes stay meaningful.
- `open-shen-command-dispatch` is generic over `Handler` and reaches it only through the game's
  hooks (§2.1), so the enum never leaves the game.
- From C0 to C6 a command not yet migrated is a legacy command: its literal, then a `Greedy` of
  raw words handed to its old parser, so `main` keeps every command working after every batch.
- `Local` takes `Args` by value: it moves into `spawn_blocking` (`handle.rs`), so it owns its
  data.
- **Canonical re-parse.** Names resolve on the frontend in the caller's language.
  `Parsed::canonical_args()` writes the line back with ids, lowercase literals and named
  parameters as `name=value` by full name, minus the target, which travels as the request's uid.
  That is what `CustomOp.args` carries, and the target game parses it again with its own tree,
  with the target supplied (§2.4). A test checks that the canonical line of every command parses
  back to the same `Parsed`.
- **Tree hash.** `CustomOp` gains an additive hash of the command's subtree: a stable hash over
  its flat wire bytes, summaries left out, so a reworded message does not read as a version
  mismatch. Target-side parse errors are reported without spans. Node keeps the lowest game's
  `CommandInfo` on a conflict and only warns, so the hash is what catches a mixed region.
- **Hash mismatch** (closing wave). `CustomOp.args` carries the words as typed, quotes kept, and
  the additive `repeated string canonical = 4` the sender's canonical words. A target whose own
  tree hash equals the sent one parses the canonical words; on a mismatch it re-parses the typed
  words with its own tree, so a line both builds read alike still runs. Only when a nonzero sent
  hash differs and the typed words do not parse does it answer `<parse error> Game N runs another
  version of the X command.`, followed by a request to retry once every game runs the same build.
  A hash of 0 means no tree was sent, so a typo answers its own parse error with no version
  sentence.
- **Target-side permission re-check** (question 23). The target game checks the nodes the line
  needs against the caller's grants before it runs anything: for a `World` command from its own
  parse of the canonical line, for an `Op` from `required_nodes`
  (`crates/open-shen-transport/src/admin/nodes.rs`, updated for subcommand nodes). The grants
  travel in `CallerInfo` (`crates/open-shen-transport/proto/admin.proto:9`, settled 49) as
  `optional string grants = 4`, so "not sent" is distinct from an empty set. Not sent (an older
  frontend during a rolling deploy): the target allows the line and logs at warn, for one release.
  The admin service fills `grants` from the token for `RunOp`. For a `run` line, the game that
  received `RunCommandReq` copies its `permissions` (field 2) into `grants` of every request it
  routes.
- **Target-side replies.** `CallerInfo` also gains the caller's language (`string language = 5`),
  so a `World` handler on another game names things in the caller's language. The line's
  language (chat and GM talk lines carry the client's) travels in `CallerInfo.language` and is
  passed explicitly through `exec`, the custom op and `world::run`; empty means not sent.
- A remote command whose game sends no tree (an older build during a rolling deploy) is
  `literal -> Greedy` and gets only the frontend's name and permission check (§2.12).

The builder then reads `.runs(Handler::Op(give_op))`:

```rust
fn give_op(args: &Args) -> Result<AdminOp, Failure> {
    Ok(grant(args.id("item")?, args.u32_or("count", 1)?))
}
```

### 2.6 Targeting

The `Player` argument (questions 2 and 3); all of it is part 1.

| Form | Means | Needs |
|---|---|---|
| `@s` | the caller | a player caller |
| `@<uid>`, `<uid>` | that uid, online or not | |
| `@a` | every player online in the region | a node RPC listing online uids |
| `@w` | every player in the world of the caller, or of the remembered target | a world-members op on the hosting game |
| a nickname | the one online player with that nickname, any case | node's online table with nicknames |

- Nicknames need new data. Node's `PlayerEntry` (`src/open-shen-node/src/store/online.rs:25`)
  holds no nickname, so a game reports the nickname to node in a new `NicknameChangedNotify`, at
  login and on every rename (as built: `LoginCommitReq` gained no field), and node gains a
  `ListOnline` RPC
  (uids and nicknames, by prefix) for `@a`, nickname resolution and completion. A nickname that
  two online players share is an error listing both uids. There is no offline nickname lookup;
  offline targets use the uid. All of it is phase T.
- `@w` needs a world-members op on the game hosting the world, a new `AdminOp` that answers the
  uids in the world (phase T). `@a`, `@w` and nicknames are expanded by
  `open-shen-command-dispatch` after the pure parse.
- `.others` and `command.selector.many` are checked in the dispatcher after expansion, since a
  nickname or `@w` can turn out to be the caller alone.
- Fan-out: one `AdminRequest` per player, at most `MAX_FAN_OUT = 8` in flight, each with its own
  deadline: the game's `reply_timeout` (10 s by default) or the time left of the fan-out's 15 s,
  whichever is shorter. Calls go out while at least 2 s of the 15 s remain; a call that runs out
  says it may still finish, and a call never sent names its player. Replies fold into one line
  (`Gave 10 Mora to 4 players.`), then the failure lines, capped with "...and N more". `@a`
  with nobody online answers `No player is online.`
- Offline uids keep routing as today; the router's `PlayerOffline` error is reworded to name the
  player and say the command needs an online one.
- Precedence: the line's target, else the remembered one, else an error. There is no implicit
  self; a player in chat types `@s` or remembers it with `target @s`.
- `target <player> | target off` takes the same grammar. A nickname is resolved to its uid when
  it is set: the line path returns a dispatch that resolves it through node, then remembers the
  uid. `@w` and `@a` are kept as typed and expand on every line. The prompt shows the remembered
  target. A chat reply ends on `Commands aim at @X.` only when its line left the slot out and
  used the remembered target; a line that types its own target gets no such ending.
- The admin API's `RunCommand.target_uid` is the remembered target for that one line; a typed
  target overrides it.
- GM talk remembers a target too (ACC-350, closing wave): a `target` line sent as a plain GM talk
  line or as a `run` with `"console": true` is remembered for the player's later lines of either
  kind until logout, within one game process. A `run` without `console` neither reads nor sets
  it, so the GM UI's page actions still carry their target (§4), and a `target` line sent that
  way is refused. `hello` and the `run` reply report the remembered target; the `run` reply
  carries no chat-style ending.
- Multi-player forms need `command.selector.many` (§2.7).

### 2.7 Permissions

Every line is checked against required grants (questions 5 and 37):

- **Subcommand nodes.** A subcommand's node is the command's own node, a `.`, and the literal
  with `-` mapped to `_`: `command.quest.finish_parent`, `command.questreport.live`,
  `admin.account.permissions.set`. Deeper literals inherit it. A subcommand literal comes before
  the `Player` argument; every other literal picks a value and gets no node, marked `.value()` in
  the builder. A command with no subcommands keeps its own node. A literal or named parameter
  may carry an extra required node, as `command.quest.force` does today. `op_node` (`nodes.rs`)
  gains the subcommand for the ops that have one (`Quest` by its action, `Clock` by its kind,
  `Spawn` by monster or gadget, `QuestReport` to `command.questreport.live`).
- **Which commands gain subcommands** is one public const in `open-shen-types`, written now from
  Appendix A, listing per command its node, its subcommand literals and its extra nodes. Each C
  batch adds a test that its registered subcommand nodes match it:
  - `abysswar start`; `actdungeon effigy|effigy2|slab|amusement|chess|irodori|fungus|fungusplot`;
    `activity score|setscorelimit`; `avatar add|level`; `chess finishmap|clearmap|level`;
    `daily refresh`; `dailytask set|claim|resetvar`; `dynamicgroup reg`;
    `expedition start|recall|reward`; `fishing cast`; `fungus capture|cultivate`;
    `fungustrain select|backup|clear`; `gacha reload`; `gallery start|stop`;
    `gcg week|level|deck|duel|hp|dice|hand`; `group event|droptag|setvar|reload|suite`;
    `grouplink register|unregister|activate|finish|clear`; `hideandseek start|match|endstage|end`;
    `home unlock_module|level`; `irodori flowerfinish`; `mpplay open|close|match|clear`;
    `permission set|replace`; `quest accept|finish|clear|finish-parent`, plus the quest
    subcommands on `main` when C1 starts, with the extra node `command.quest.force`;
    `quest-report live`; `rankedmatch finish`; `rolecombat win|reset`;
    `sceneplay open|close|battle`; `serverbuff add|del`; `spawn monster|gadget`; `talent unlock`;
    `talk finish`; `team set`; `time set|shift|reset`; `train call`; `vintage booth|hunt`;
    `widget clearcd|catch|net`; `wintercamp snowman`.
  - Values, no node: `godmode on|off`, `kill self|config|gadget`, `killall all|force`,
    `openstate all|reset`, `questblock unlock|normal`, `recharge mcoin|card|battle-pass`,
    `weather clear`, `chatban off`, `abysswar start level|region`, `sceneplay battle 1|2|3|4`,
    `gcg hp char|card`, `grouplink unregister force`, `actdungeon irodori hard`,
    `quest-report live json`.
- **Grants and denials** (phase S1, reworked): an exact grant grants only itself. An exact
  denial, `-a.b`, denies `a.b` and its whole subtree; a wildcard denial, `-a.b.*`, denies the
  nodes below `a.b` but not `a.b` itself, so `*,-admin.*` still allows `admin`. Both hold in
  `allows` and in `covers` (`PermissionSet`, `crates/open-shen-types/src/permission.rs`). A
  denial always wins. There is no grant-side `is_above` check. So
  `command.quest.*,-command.quest.clear` runs `quest accept` but not `quest clear`, and
  `*,-command.quest` keeps denying every quest subcommand.
- **`.others`** stays one node per command (`command.quest.others`, settled 48), needed when the
  target is not the caller; a console or token caller always counts as others.
- **Multi-player forms** (`@a`, `@w`, question 4) need one global node,
  `command.selector.many` (settled 48), on top of the command's node and `.others`. The registry
  reserves the command name `selector`.
- The registry validates every implied node and its `-<node>.others` form within the 56-byte
  cap, and rejects a subcommand literal that collides with `others` or an extra node.
- **`NodeDef::grant`** lets a literal name its own node in place of the implied one, at any
  depth and even on a `.value()` literal; a nested grant replaces the outer node for its path.
  Only granted nodes may repeat across branches: two implied nodes that collide, such as sibling
  literals `finish-parent` and `finish_parent`, still fail the build. When every branch grants,
  the command's node runs no line alone and grants nothing alone, so `help`, `COMMANDS.md` and
  refusals leave it out: a caller holding none of the nodes is told the node of the branch they
  typed, or every node some line would run on. A tree counts as granting when no line runs on its
  node alone and some node is not the implied `<command>.<word>` of a first-level literal, since
  a tree read from the wire cannot tell the two apart. `SPLIT_COMMANDS` lists only commands with
  implied subcommand nodes.
- `help`, suggestions and `hello.tree` are filtered to what the caller may run. GM talk keeps
  `allowed: false` entries so the panel can grey them out: `allowed` is per node in
  `hello.tree`, and a command is `allowed` when some runnable path under it is, so the GM UI's
  check by command name keeps working. The admin service keeps `required_nodes` for `RunOp`.
- The target game re-checks every routed command (§2.5, question 23).

**Grant migration** (phase S2). Stored grants are rewritten by a versioned, idempotent Rust data
step, recorded so it runs once, and a second run changes nothing. It is not static sqlx SQL,
since each account's rewrite depends on what it holds. Only the commands in the const above are
rewritten, by one pure function in `open-shen-types`:

- An exact grant `command.x` becomes `command.x` (kept, so a rollback keeps working, settled 47),
  `command.x.*`, and a denial of each extra node the holder did not hold before
  (`-command.x.others`, `-command.x.force`). Never a denial of a subcommand node.
- A denial `-command.x` stays as it is; it already denies every subcommand.
- A wildcard denial `-command.x.*` (today: no `.others`, no `.force`) becomes the explicit
  denials of the nodes it denied before, `-command.x.others` and `-command.x.force`, so the
  holder is not locked out of the subcommands.
- A wildcard `command.x.*` in a set that does not grant `command.x` granted no subcommand before;
  it becomes the nodes below the command it granted (`command.x.others`, `command.x.force`).
- An exact subcommand node such as `command.x.accept` in a set that does not grant `command.x` is
  removed.
- Every other node is kept as written.

It runs on stored accounts only, in every backend under `crates/open-shen-data/src/backend/`
(SQLite, PostgreSQL, MySQL and MongoDB), rewriting the stored `PermissionSet::to_db_string` form
(`permission.rs`). An account that would pass the 64-node cap stays unchanged and is logged at
warn.

Config strings are not rewritten on read: admin tokens' `[[admin.tokens]] permissions`
(`src/open-shen-admin/src/config.rs`) and `[sdk] default_permissions`
(`src/open-shen-sdk/src/config.rs`). Their loaders log a warning for each exact node that reaches
no subcommand, and the wiki tells operators to add the wildcard themselves.

Exact nodes written after the migration, by `permission set` or the admin API, are not
rewritten. `permission set` warns when it is given an exact node of a command that has
subcommand nodes. The operator notes in the wiki say which binary the migration first ran on.

**`testing.widget.ignore_cd`** is fixed here (question 24): `seam/widget/mod.rs:212` and `:297`
pass `PermissionSet::empty()`, because permissions live on the session locator, out of the
world's reach (`mod.rs:493`). The player's grants, read at login (`login/account.rs:29`), are
also written into the world and passed to the widget code.

### 2.8 Replies and style

```rust
pub enum Style {
    Plain, Muted, Heading, Command, Argument, Value, Player, Success, Warning, Error,
}

pub struct Span { pub text: String, pub style: Style }
pub struct Text(Vec<Span>);

pub struct Reply {
    pub status: Status, // Success, Info, Warning, Error
    pub lines: Vec<Text>,
    /// Indexes into `lines` where chat starts a new message; other frontends ignore them.
    pub breaks: Vec<usize>,
}
```

- Handlers never write color codes; they pick a `Style`. A nickname may carry the `Player` style
  and a mail title stays `Plain`; the renderers neutralise `<` and control characters in every
  span, so player-supplied text cannot open a tag whatever its style.
- `Text` is built with builder methods or a format-like macro (question 26), which produce the
  same value:

  ```rust
  Text::new().plain("Gave ").value(count).plain(" ").value(item).plain(" to ").player(who)
  text!("Gave {count:value} {item:value} to {who:player}.")
  ```

- One Genshin-like palette maps each `Style` to a color, shared by ANSI and rich text (question
  9). A starting point, tuned in phase H: `Heading` gold, `Command` light blue, `Argument` pale
  blue, `Value` cream, `Player` anemo teal, `Success` dendro green, `Warning` geo amber, `Error`
  pyro red, `Muted` grey. ANSI uses 24-bit color when the terminal says so, else the nearest of
  256.
- Renderers, all part 1: `Ansi` (the terminal on a TTY; off for `NO_COLOR`, `TERM=dumb` or
  `[game.console] color = "never"`), `Plain` (non-TTY, audit), `UnityRich` (the Server contact
  chat, question 8) and `Spans` (GM talk `run.styled`, node and admin `styled`).
- Plain output prefixes error lines with `Error: ` (question 7) and nothing else.
- A parse error renders the offending word in `Error` style inside the echoed line. On the plain
  renderer a caret line points at it:

  ```
  Expected a whole number for count, but got "ten".
  give @s mora ten
               ^^^
  Usage: give <player> <item> [count]
  ```

- Styled lines travel as a new field beside the plain strings (question 27): `AdminCommandRsp`,
  `RunCommandRsp` and the admin API's `OpReply` keep `output` and gain `repeated StyledLine
  styled`, so old consumers keep working.

### 2.9 Voice guide for command messages

Every message is rewritten once, in the documentation register the wiki uses (formal, no
contractions, question 6). Part 1 rewrites all of them: the tree's own messages in phase A and
every handler's in the migration batch that moves it.

- A full sentence, sentence case, ending in a period.
- Success says what changed, with the values: `Gave 10 Mystic Enhancement Ore to Lumine
  (100000001).` Never `ok`; a command with nothing to report says what it did: `Healed 4
  avatars.`
- An error says what is wrong, then what to do: `No item is called "mroa". Did you mean Mora
  (202)?` `Player 100000002 is offline. This command needs an online player.`
- No internal names: no table names, no "official GM", no `{:?}` dumps. A client refusal reads
  `The game refused it (retcode 2034, RET_AVATAR_NOT_EXIST).`
- Counts get thousands separators (`1,000,000`); ids never do (question 28).
- Status carries the color.
- One message fits one chat message (500 characters).

The rewrite list includes the router's own strings in
`crates/open-shen-transport/src/admin/router.rs` ("queued for next login", "queued offline op",
"kicked {uid}", "{} online", "announced", "mail {} sent to {uid}") and the `AdminError`
`Display` texts. Router-written messages name the uid only, since the router has no nickname. A
queued grant must not read as given.

`kobe-voice`'s docs check (`style_check.py --register docs`) runs over the message catalogue
when the batches are done.

### 2.10 Help

- `help [page]`: the commands the caller may run, in alphabetical order (question 10), one line
  each: the command in `Command` style, its shortest usage in `Argument` style, the summary in
  `Muted`.
- Paging (question 11): the terminal shows 15 commands a page. In chat each command is its own
  message, 8 a page, with a header message and a footer message, which is exactly the 10
  messages `split_reply` allows (`MAX_MESSAGES`, `chat.rs:19`); chat pages by `help <page>`
  (question 34). GM talk is unpaged.
- A chat reply of several messages is a `Reply` with `breaks`: the chat frontend sends each part
  as its own message, still within the 10 messages. Phase H owns it. `help <command>` in chat
  shows at most 8 paths, with a footer pointing at `help <command> <subcommand>`.
- Header `Commands (page 2 of 9)`, footer `Type help 3 for the next page, or help <command> for
  details.`
- `help <command> [subcommand...]`: every runnable path under it with its summary, its named
  parameters, aliases, what it targets, and its permission nodes only when the caller holds `*`
  (question 32).
- **Declared nodes.** A plugin declares each node it checks outside any command with
  `Registrar::permission` (`testing.widget.ignore_cd`). Help lists them on its last pages, only
  to callers holding `*`, and only the ones the caller's set allows, even when the declaring
  plugin's commands are hidden from that caller (intended). Declared nodes stay on their own
  game and never travel on the wire, so help on one game does not list another game's (an
  accepted limit, closing wave).
- An unknown command, subcommand or name answers with the three closest by edit distance
  (question 30): `Unknown command "gvie". Did you mean give, gcg or gacha?` It uses `strsim`,
  already in `Cargo.lock` at 0.11.1, added as a workspace dependency, so the lock gains no crate.
- Chat: `split_reply` cuts by characters and would split inside markup. The chat renderer splits
  on whole styled lines before rendering and counts the markup.

### 2.11 The server console

- New workspace dependency `rustyline` 18.0.1 (questions 12 and 36). Its `ExternalPrinter`
  behaviour is unverified: thread safety when called from the tracing worker, lines printed while
  no read is pending, and how it meets the lossy `non_blocking` queue. Verifying them is the
  first step of phase F.
- The editor runs on Unix and on a Windows console or pseudoconsole.
- The editor runs only when stdin and stdout are TTYs, `TERM` is not `dumb`, and the process is
  in the foreground (`tcgetpgrp(0) == getpgrp()`, Unix only). Otherwise the current line reader
  stays.
- `Completer` calls `suggest` with the console caller (`*`) over the local tree and node's trees,
  the game's `Lookup` for names, and a cached copy of node's online list for nicknames, since the
  completer cannot wait on an RPC. `Hinter` shows the rest of the best suggestion, or the next
  argument's usage, in grey. No `Highlighter`.
- Logging: `open-shen-bootstrap`'s `init_logging` (`crates/open-shen-bootstrap/src/logging.rs:39`)
  writes through a switchable stdout. While the editor runs, every log line goes through
  `ExternalPrinter`, so the prompt redraws below it instead of being overwritten. Replies go the
  same way.
- Prompt (question 33): `> `, or the remembered target, `@100000001 > ` or `@w > `.
- Ctrl-C (question 13) on a non-empty line clears it. On an empty line it starts the graceful
  shutdown: it sends SIGINT to the process (`libc::kill(getpid(), SIGINT)`), so the existing
  `ShutdownSignal` (`crates/open-shen-bootstrap/src/shutdown.rs`) handles it, the all-in-one
  included, where the game only holds a child token. A second Ctrl-C then forces the exit as
  today. On Windows it calls `request_shutdown` instead, since a console event would reach every
  process on the console. Ctrl-D closes the console only, as EOF does today.
- The terminal mode is restored on shutdown and in a panic hook, since `process::exit` skips
  destructors.
- History lives in memory only (question 14).
- Config: `ConsoleConfig` is `deny_unknown_fields` (`src/open-shen-game/src/config.rs:585`), so
  the one new key, `color`, breaks a rollback to an older binary. The plan adds it to the example
  config and the wiki with a rollback note.
- Docker: `tty: true` is opt-in documentation only, never in the shipped compose files. It turns
  on ANSI in every log line (`logging.rs` sets `with_ansi` from `is_terminal`) and merges stderr
  into stdout.

### 2.12 The tree on the wire

- **GM talk** (additive on `v: 1`, question 16):
  - `hello` gains `tree`: the flattened tree for this player, `allowed` per node, with other
    games' commands merged from node's trees.
  - `run` gains `styled`.
  - No `suggest` op: `IN_FLIGHT_LIMIT` (4) is shared with `run`. The panel completes literals,
    argument shapes and named parameters from `hello.tree`, and names with a debounce through a
    new search op, `names { kind, prefix }`, over every lookup kind (settled 50, phase W1),
    beside the `items`, `avatars` and `quests` ops it keeps.
- **Node** (question 15): `CommandInfo` (`node.proto:40`) gains `repeated CommandTreeNode tree =
  7` and `string summary = 8` (`schema.lock` updated). `tree` is the command's subtree,
  flattened, index 0 the literal. Node keeps the trees of stock commands too, which it never
  lists today (`node.proto:46`), so the admin API can complete them. A game that sends no tree is
  treated as `literal -> Greedy`.
- **Reading a row** (closing wave). The dispatcher installs other games' commands from the trees
  they send and forwards `tree_hash` as received; `tree_hash` 0 means no tree. An argument type
  with no kind this build knows (a newer game's, such as `duration` read by an older one) reads
  as `ArgType::Unknown`, which takes the rest of the line and passes it on, and stops the
  structural check there. A tree that cannot be read or that the registry checks refuse installs
  as a raw-word legacy row, still routed by its sent hash. The dispatcher and the admin service
  both go through one shared `CommandInfo::row_tree` (`open-shen-transport`
  `command_tree.rs`), so they read every row alike.
- **Node, online players**: `NicknameChangedNotify` (sent at login and on a rename) and `ListOnline`
  (§2.6, phase T).
- **Game to game**: `CustomOp` gains the tree hash, `CallerInfo` the caller's grants
  (`optional`, settled 49) and language, `AdminCommandRsp` the styled lines, and `AdminOp` the
  world-members op for `@w` (phase T), all additive. The routed request carries the raw and the
  canonical line for the audit row (§2.16, C0).
- **Admin API**: `OpReply.styled`, `ListCommands` and `SuggestCommand` (§2.14). A game answers
  forwarded suggestions on a new subject, `R.game.{id}.admin.suggest`, beside `.command` and
  `.run` (phase W3).

Flat node, as JSON:

```json
{ "kind": "argument", "name": "count", "children": [], "executable": true,
  "type": { "id": "int", "min": 1, "max": 1000000 }, "suggest": "none" }
```

Offsets are UTF-8 byte offsets into the line (question 29).

### 2.13 What gets tests and what gets in-game checks

Unit tests in `open-shen-commands`, all pure:

- the reader: quoting, escapes, spans and the quoted bit, plus the CLI round trip kept from
  `args.rs`
- each `ArgType`: parse, range, hint, wire description, suggestions
- the `Player` grammar: `@s`, `@<uid>`, `@a`, `@w`, a bare uid, a nickname word; quoted `"@a"` is
  text; `@s` from a console caller is an error; a bare number or nickname the stub resolver does
  not know is not a player
- the target slot: after the subcommand literals with value literals after it (`kill <player>
  self`), left out with a remembered target, an error without one; with a remembered target,
  `mail 100000002 Hello Body` and `tp 100000002 1 2 3` are refused naming both readings, and
  `@<uid>` or `@s` settles them; the target-supplied mode parses a canonical line with no
  `Player` word
- named parameters: `lv90`, `lv=90` and `level=90` mixed in one line and in any order, the bare
  prefix only before a digit (`lvabc` is unknown), unknown and repeated parameters, a quoted
  `"lv90"` stays positional, nothing positional after a named parameter, `mail ... 202:10
  limit=1` and `spawn monster ... <affix> x5` ending their runs, the registry's prefix and
  `Choice` collision checks
- the canonical line of every command parses back to the same `Parsed`
- the parser: literals in any case, literal over argument, optional chains, unions, the
  furthest-error rule, merged expectations
- lookups, with a stub `Lookup`: an ambiguous name lists its candidates with ids and detail, a
  hand-written alias wins, a decimal id outside the table fails unless unchecked, a dependent
  lookup sees the parsed arguments and the target
- `Args`: a missing or mistyped name returns a `Failure`, never a panic
- suggestions at a cursor inside a word, after a space, inside quotes; literals inserted in
  lowercase, a unique name quoted, a shared name as its id with the name as the hint
- usage and help: generated lines, alphabetical paging, 15 a terminal page, 8 a chat page with
  header and footer as separate messages, the permission filter, nodes shown only to `*`, the
  three closest names
- `Text`: the builder and `text!` give the same value
- renderers: ANSI, plain with carets and `Error: `, rich text with player text neutralised, chat
  splitting on whole lines, one palette for ANSI and rich text (one test over every `Style`)
- the flat wire form round trip; the tree hash is stable and ignores summaries
- the registry: node caps with `.others`, subcommand collisions, the reserved name `selector`, at
  most one `Player` per path with literals after it allowed, the `target` builtin's grammar, the
  node names `command.quest.finish_parent`, `command.questreport.live` and
  `admin.account.permissions.set`

Unit tests in `open-shen-types`: the reworked S1 rules (an exact grant grants only itself; a
denial covers its whole subtree in `allows` and `covers`), and the grant migration function: an
exact node kept beside its wildcard and the extra-node denials, `*,-command.quest` still denying
every quest subcommand, `-command.x.*` rewritten to explicit denials, a second run changing
nothing, a set over the cap left unchanged, non-command nodes and commands outside the const
untouched, and a migrated non-`*` granter editing a migrated account.

Unit tests in `open-shen-command-dispatch`, on the pure parts pulled out of the async path: the
fan-out cap and per-call deadlines, folding with "...and N more" when replies differ, outcome
mapping, the `.others` and `command.selector.many` checks after expansion (a nickname or `@w`
that is only the caller needs neither), and `target_uid` as the remembered target with a typed
target overriding it.

Game unit tests: every command's tree builds (one test over the game's and every plugin's
commands), each command accepts its clean forms and rejects the retired ones (Appendix A, §2.4),
each C batch's subcommand nodes match the const (§2.7), the game's `Lookup` over a fixture pack
(ambiguity, aliases, the English fallback), the target re-check refuses a line whose node the
caller lacks and allows one with no grants sent, the widget code honours
`testing.widget.ignore_cd`, the migration data step on every data backend's test harness, run
twice, `permission set` warning on an exact node of a command with subcommands, and the command
reference page test (§2.15).

In-game checks, recorded in `docs/CATALOGUE.md` when the code lands, unticked:

- `help` in the Server contact chat sends each command as its own message, 8 a page between a
  header and a footer message; `help 2` sends the next page.
- Chat replies show their colors (rich text renders in the chat window).
- A parse error in chat names the bad word and the usage in one message.
- GM UI: `hello` returns the tree for the logged-in player, other games' commands included, and
  the GM UI's page actions still work with their target added.
- Nickname targeting: `give <nickname> mora 10` reaches that online player.
- `@w` fan-out in co-op: `heal @w` heals every player in the world and answers with one folded
  line.
- `@a` with two clients online reaches both and answers with one folded line.
- A chat player holding `command.quest.*,-command.quest.clear` is refused `quest clear @s 351`
  and allowed `quest accept @s <quest>`.
- In chat, after `target @s`, a line with the target slot left out runs on the caller.
- GM UI: quest var, global and rollback still work after C1.
- A nickname containing `<b>` shows literally in the Server contact chat.

A manual terminal check, not an in-game one and not a `CATALOGUE.md` item: on a real TTY the
console editor keeps the prompt below the log lines while the server logs.

### 2.14 The admin side

Today the admin service forwards a `RunCommand` line after checking `admin.run`, and the game
parses it and checks the command's node. In part 1 (questions 18 and 41):

- `OpReply` gains `repeated StyledLine styled` beside `output`, additive. The CLI renders it with
  the crate's ANSI renderer on a TTY and prints `output` otherwise. A parse error carries its
  span.
- `ListCommands` and `SuggestCommand` on the admin API, answered from node's merged trees with
  the crate's `suggest`, filtered by the token's grants. Literals, argument shapes, named
  parameters and players complete there. The admin service has no pack, so it forwards name
  suggestions to a game on `R.game.{id}.admin.suggest` (settled 51, phase W3).
- The admin service parses a `RunCommand` line with node's tree before routing it, structurally:
  its `Lookup` accepts any word, so names are checked on the game. It refuses a malformed line
  with the same error the game would give.
- `RunCommand.target_uid` is the remembered target for that line; a typed target overrides it.
  The API keeps no target between lines, so a `target` line itself is refused.
- The CLI gains `shell`: a `rustyline` editor whose completer calls `SuggestCommand`. `run` stays
  for scripts.
- The admin service's typed ops (`RunOp`) and their nodes (`AdminNode`, `required_nodes` in
  `open-shen-transport`) are not commands and stay, with `nodes.rs` updated for subcommand nodes.
  The permission types stay in `open-shen-types`, where the admin service and the crate both
  read them.

### 2.15 The command reference page

`docs/wiki/COMMANDS.md` (question 21) is generated by `open-shen-commands`'s `doc.rs` from the
game's full registry: per command its summary, usage lines, named parameters, aliases, what it
targets and its permission nodes, in the wiki's formal register. A game test builds the registry,
renders the page and compares it with the file; on a difference it fails and says how to
regenerate it with a bless variable, `OPEN_SHEN_BLESS_COMMANDS=1`, the pattern `schema.lock`
already uses (`OPEN_SHEN_BLESS_LOCK`, `crates/open-shen-protobuf-compiler/src/lock.rs:10`). The
test needs every command feature on, which the workspace test run gets through the root crate's
`full` default (`src/open-shen/Cargo.toml:15`). The game's `[features]` has no default, so the
test is `cfg`-gated on every command feature and is skipped by a targeted `cargo test -p
open-shen-game` instead of failing on a partial page. Phase K lands after C1, the first batch
with commands on the tree. `docs/wiki/README.md` links the page.

### 2.16 Audit rows

Every audit row carries the raw line as typed and the canonical line the target ran (question
22). The router keeps writing the row, one per routed request (`router.rs:54-85`, `audit.rs:37-52`),
so an `@a` fan-out writes one row per player, and the admin API's `RunOp` keeps its row. The
routed request gains the raw and the canonical line, and the row stores both: `AuditEntry`
(`crates/open-shen-transport/proto/sdk.proto:136`) gains two additive strings, the SQL backends
two new columns on `admin_audit` (a new migration per backend), MongoDB two new fields. A routed
custom command is named by its command name instead of `custom`. The extra frontend row for
`admin.run` goes, so such a line writes one row. The dispatcher writes rows only for what never
reaches the router: refusals and `Local` calls. All of it is phase C0.

### 2.17 Positions and locations

Two argument types (human, 2026-12-10), on `feat/commands-position-argument`, for `tp` first.

| `ArgType` | Words | Parses | Usage |
|---|---|---|---|
| `Position` | 1 or 3 | a player to go to, or `x y z` | `<player\|x y z>` |
| `Location` | 1, 3 or 4 | a `Position`, then a scene after `x y z` only | `<player\|x y z [scene]>` |

```rust
pub enum Axis { Absolute(f32), Relative(f32) }

pub enum Position {
    /// Where this player stands; `@s` is already the caller's uid.
    Player(Uid),
    /// `scene` only ever follows three axes, and only in a `Location`.
    Axes { axes: [Axis; 3], scene: Option<u32> },
}

/// Where the caller stands, read on their own game.
pub struct Origin { pub scene: u32, pub pos: [f32; 3] }
```

- **Grammar.** An axis is a finite float, `~` or `~<float>` (`~-5`); each axis is absolute or
  relative on its own, so `~ 200 ~-5` mixes them. `~abc`, `~inf`, `inf` and `NaN` are no axis,
  and a quoted word is never one, as the `Player` type and completion read quotes. The player
  form is `@<uid>`, `@s` from a player, a known bare uid or an online nickname, read as the
  `Player` type reads them; `@a` and `@w` are refused, since a position names one player.
- **Which form** (orchestrator (a)): the three-word form when the next three words all read as
  axes, else one word as a player. When that word is no player, the error is the `Player` type's
  unless the word looks like an axis (unquoted, starting with `~` or reading as a finite float)
  and is not a bare uid standing alone. An axis-like word gets the first of up to three words that
  is no axis, named with its axis, or, with every word an axis but fewer than three, the sentence
  that a position is one player or three coordinates; two words are refused this way. So
  `tp @s 5` and an offline nickname `inf` answer as players, and `tp @s 1 2` as two coordinates.
  A known uid followed by a word that reads as an axis gets the same position error as if the uid
  were no player (`tp @s <uid> 5` is two coordinates, `tp @s <uid> 1 2x` names z).
- **Location's scene** goes through the `scene` lookup, as `tp`'s `scene` did, and only after
  `x y z` (orchestrator (f)); any other word after the player form is refused with that sentence.
  The admin service's shape check, which has no pack, reads any scene name as id 0.
- **Value.** `ArgValue::Position(Position)`, read by `Args::position`. It survives the JSON of GM
  talk's `names` args. Its canonical words are `@<uid>`, or the three axes, a relative one kept as
  `~` or `~<n>`, then the scene id; they parse back to the same value.
- **Destination grant** (human, 2026-12-10): a destination player other than the caller needs the
  command's `.others`, as a target other than the caller does; `tp @s @s` and coordinates need
  only `command.tp`. `Args::destinations` lists a line's position players, and
  `CommandTree::for_target` counts them with the target's uids, so every command with a position
  gets it. The dispatcher refuses with the usual permission reply and audit row. Only a target's
  check counts them, so the game's `CommandRegistry::new` refuses a position in a command with no
  target (`CommandError::PositionWithoutTarget`). The router's `required_nodes`, which the target's
  game rechecks and the admin service applies, counts the `TeleportToPlayerOp` destination the
  same way. Admin API v1 `RunOp` cannot build `TeleportToPlayerOp`, as it cannot build `Clock` or
  `WorldMembers`; an operator reaches it through a `RunCommand` `tp` line, where the router's
  `required_nodes` still applies.
- **Resolution** (human: `~` is the caller's position; orchestrator (c)): the dispatcher resolves
  every relative axis on the caller's own game, after the grants pass and before the handler
  builds anything, through a hook, `Hooks::origin(uid)`, which reads the caller's scene and avatar
  position from their world. It reads it only for a player's line holding an unquoted word that
  starts with `~`, so no other line pays for a world query. Resolving is pure:
  `Args::resolve_positions(caller, origin)`.
  - A line from the console, the CLI or the admin API has no position, so a relative axis is
    refused with a sentence asking for X Y Z (orchestrator (b)). A player whose position cannot
    be read, between scenes or at a spot that is not finite, is told the same.
  - A relative position with a scene other than the caller's current one is refused
    (orchestrator (d)). A relative position takes the caller's scene.
  - `~` may only move the caller or a player in the caller's own world (`Hooks::same_world`, one
    world task on this game); anyone else online is refused before resolving, pointing at
    `tp @<uid> @s`, since the caller's scene id would land them in their own world (orchestrator,
    2026-12-10, after writer (g)). One the online table lacks is told they are offline instead.
    An operator's `~` is refused for having no position instead.
  - An axis whose sum leaves the `f32` range is refused.
  - The canonical words, and so the audit row, keep `~`. A `World` or `Remote` command forwards
    its words as typed, so they would reach the target unresolved; until that is built the game's
    `CommandRegistry::new` refuses a position under either with `CommandError::PositionForwarded`,
    over the stock commands and every plugin's. `Op`, `Local`, `Account` and `Proto` handlers get
    the resolved `Args`. The core registry cannot check it, as its handler type is generic.
- **Destination player** (human: same game; orchestrator (e)): the op carries the destination
  uid, and the target's game, before it runs the op, reads that player's scene and position from
  their world on the same process. A destination offline or on another game process is refused
  with one sentence naming both players; one between scenes, or held by this game but not yet in
  its player index, is told it is still loading; one at a spot that is not finite is told the
  server cannot read its position. A
  destination standing in another world's scene sends the target to that scene id in the
  target's own world, as an absolute `tp` with a scene does.
- **`tp`** is `tp <player> <player|x y z [scene]>`. Coordinates keep `TeleportOp`; a player
  travels as a new `AdminOp` variant, `TeleportToPlayerOp { uint32 to_uid = 1 }` (field 22), node
  `command.tp`, audited as `teleport_to_player`. A game older than the variant reads the op as
  unset and answers `WrongServer`, so the line is refused, not misread (as the duration forms,
  §2.12, §4); the router turns that into a sentence saying the target's game server must be
  updated before it can teleport to a player, as `@w` does.
- **`tp <player> scene <scene>`** (from `feat/quest-state-verbs`) stays beside the `location`
  argument, sending `TeleportOp { scene_id, born: true }` (field 6; field 5, the branch's old
  `to_uid`, stays unused). The parser tries a matching literal before any argument and does not
  backtrack, so `tp @s scene 3` is the born-point form; a player named `scene` is reached as
  `@<uid>`. Completion in the slot after the target offers `scene` beside `~` and the players.
- **Wire.** `position` and `location` in JSON, `CommandPositionArg` (field 10) and
  `CommandLocationArg` (field 11) of `CommandArgType`, empty messages. An older reader reads them
  as `ArgType::Unknown`, which passes the rest of the line on (§2.12).
- **Completion.** The first slot offers the online nicknames, as the `Player` type lists them,
  and `~` to a player caller only. After one or two axes it offers `~` (again only to a player)
  and hints the rest (`<y> <z>`); after three in a `Location` it offers scenes. Every frontend
  shares this through core `suggest`. A player caller on the admin run or suggest path whose game
  does not host them is still offered `~`, since `Context` cannot tell where they stand; the line
  is refused for an unread position when it runs.
- **Tests.** Unit: the grammar (1 word, 3 words, two words refused, mixed axes, `inf`, `~abc`,
  quoted words), the form decision with its errors, the canonical and JSON round trips, the wire
  round trip and the old reader's `Unknown`, suggestions, the resolution maths and refusals (b),
  (d), (f), the world check, the destination grant, the registry guard, the destination refusals
  (e) and `tp`'s ops. In-game (ACC-222): a teleport to a player, the destination grant,
  `tp @s ~ ~10 ~` from chat, mixed axes, `~` from the console, `~` with another scene, an offline
  destination, `~` for a player in another world.

## 3. Phases

Each phase is one branch, gated (`rust.md`), reviewed by two adversarial reviewers, fixed by a
separate agent. Part 1 is every phase below but the last row. The batches land on `main` one by
one, and no release is cut between the first migration batch and the last (question 1). `main`
keeps every command working after every batch, since the live server deploys from `main`: a
command not yet migrated runs as a legacy command (§2.5) until C6.

Each C batch moves its commands as §2.1 says, reports every command's destination crate, adds the
test that its subcommand nodes match the const (§2.7), rewrites its handlers' messages (§2.9) and
blesses `docs/wiki/COMMANDS.md`.

| Phase | Scope | Branch | After |
|---|---|---|---|
| A | `crates/open-shen-commands`: tree, builder, named parameters, reader, arg types with `Player` and the `Lookup` trait, parser (with the target-supplied mode), errors, suggestions, usage, registry, line path, `Text` with its builder, `text!` and the plain renderer, flat wire form | `feat/commands-core` | |
| R | Done: `console/` split into the game's `commands/`, `admin/`, `chat.rs`, `gm_talk.rs` and `console.rs` (§2.1); no behaviour change | `refactor/game-split-console` | |
| P1 | New name kinds in the reader (`NameKind`, `format_minor`), the matching kinds, open state names and hand-written aliases in the pack tool (018) | `feat/resources-name-kinds` | |
| P2 | Proto enums emit `ALL` and an any-case, prefix-optional `from_name`; `code_enum!` gains the same | `feat/protobuf-compiler-enum-names` | |
| S1 | Reworked: an exact grant grants only itself; a denial covers its whole subtree in `allows` and `covers`; no grant-side `is_above` check | `fix/types-permission-covers` | |
| C0 | `crates/open-shen-command-dispatch`, generic over the handler through the game's hooks (routed send, `Local` runner, account call, player resolver); every frontend switched to the crate's line path; the game's `Lookup` over the pack and enums and its player resolver; every not-yet-migrated command kept as a legacy command; the builtins `help` and `target`; the audit row's raw and canonical line (request fields, `AuditEntry`, SQL columns, Mongo fields) and the extra `admin.run` row removed | `feat/command-dispatch-pipeline` | A, R, P1, P2 |
| S2 | Grant migration: the subcommand const, the pure function, the versioned Rust data step on every backend for stored accounts, a load warning per exact node reaching no subcommand in admin tokens and `[sdk] default_permissions` (not rewritten on read), `permission set`'s warning, the grant guard checking a granted set as a whole, wiki | `feat/types-command-grant-migration` | S1 |
| C1 | `give`, `tp`, `spawn`, `prop`, `unlockmap`, `godmode`, `quest` (with every quest subcommand on `main` when it starts), `heal`, `kick`, `list`, `announce`, `mail`, `recharge`, `time`, `permission` onto the tree and `Args`, with subcommand nodes, `op_node` per subcommand and the router's strings; `Registrar::command`; the GM UI's `give` and `quest` lines (`accept`, `finish`, `clear`, `finish-parent`, `var`, `global`, `rollback`) in step | `feat/game-commands-stock-ops` | C0, S2 |
| K | `doc.rs`, the feature-gated stale-page test and the first `docs/wiki/COMMANDS.md`; each later batch blesses it | `feat/commands-reference-page` | C1 |
| C2 | `lockpoint`, `quest-report`, `questblock`, `talk`, `mpblock`, `relog`, `chatban`, `avatar`, `talent`, `team`, `weather`, `clock`, `dailytask`, `daily`, `openstate`, `train`, `abysswar`, `gacha`; the GM UI's `avatar`, `talent` and `team` lines in step | `feat/game-commands-player-world` | C1 |
| C3 | `combat.rs` (`kill`, `killall`, `energy`, `hp`, `serverbuff`) and `scene.rs` (`suite`, `dynamicgroup`, `group`, `worktop`, `leveltag`, `dungeon`, `dungeonteam`, `randtask`) | `feat/game-commands-combat-scene` | C1 |
| C4 | `actdungeon`, `activity`, `chess`, `expedition`, `fungus`, `fungustrain`, `hideandseek`, `irodori`, `rankedmatch`, `rolecombat`, `vintage`, `wintercamp` | `feat/feature-activity-commands` | C1 |
| C5 | `gcg`, `home`, `grouplink`, `areaexplore`, `fishing`, `widget`, `sceneplay`, `mpplay`, `gallery` | `feat/game-commands-features` | C1 |
| C6 | Delete `ArgReader`, `Names`, `commands/args.rs`, every old parser and the game's legacy command definitions; the tree-less peer path stays for one release (§7) | `refactor/game-remove-old-parsers` | C2-C5 |
| S3 | Target-side permission re-check with `CallerInfo.grants` (`optional`) and the admin service filling it for `RunOp`; `testing.widget.ignore_cd` | `feat/game-command-recheck`, `fix/game-widget-ignore-cd` | C1 |
| T | `@a`, `@w`, nicknames and fan-out; node's nickname table, `NicknameChangedNotify` and `ListOnline`; the world-members op for `@w` | `feat/node-online-nicknames`, then `feat/command-dispatch-selectors` | C0 |
| H | Palette, `Ansi`, `UnityRich` and `Spans`, paged help, did-you-mean, rich text in `chat.rs`, chat replies of several messages | `feat/commands-styles-help` | A, R |
| F | Verify `rustyline` first, then the `#[cfg(unix)]` console editor, the bootstrap log printer, the prompt | `feat/game-console-editor` | A, C0; W2 for remote trees |
| W1 | GM talk `hello.tree` (`allowed` per node), `run.styled` and the `names { kind, prefix }` op | `feat/game-gm-talk-tree` | A, H, C0 |
| W2 | Node `CommandInfo.tree` and `summary`, stock trees kept, `CustomOp` hash, `CallerInfo.language`, styled `AdminCommandRsp`, transport conversions | `feat/node-command-trees` | A |
| W3 | Admin API `OpReply.styled`, `ListCommands`, `SuggestCommand` with the game's `R.game.{id}.admin.suggest` subject, the structural line check before routing, `target_uid` as the remembered target | `feat/admin-command-api` | W2, C0 |
| W4 | CLI styled rendering and `shell` | `feat/cli-command-shell` | W3, H |
| G | GM UI completion from `hello.tree` | in `open-shen-tools` | W1 |
| later | Completion of world-state values (owned avatars, entities, loaded groups, running quests) | | |

Parallel work:

- A, P1, P2 and S1 start together; they touch disjoint crates. R is done.
- After A: H and W2; S2 after S1. C0 after A, P1 and P2.
- C1 sets the pattern and goes alone after C0 and S2. C2 to C5 then run in parallel, each in its
  own files, adding their registrations in sorted position; C6 waits for all four. K, S3 and T
  run beside them.
- F follows C0; W1 needs H and C0; W3 follows W2 and C0, W4 follows W3.
- S2 lands before C1: C1 is the first branch that requires subcommand nodes.
- The quest grammar is moving on `feat/gm-quest-book` (another agent; `quest
  fail|rollback|var|global`, and `gm_talk` becomes a folder). Whichever of R and that branch
  merges second rebases; C1 migrates whatever quest subcommands are on `main` when it starts.

## 4. Constraints the migration keeps

- Grammars change. Every Appendix A form is replaced by its clean form (§2.4) with no alias for
  the old one, and the target moves into its slot. A line with no target fails unless a target is
  remembered.
- The GM UI's hard-coded lines in `open-shen-tools` (`give {id} {count}`, `avatar add|level`,
  `talent unlock`, `team set`, `quest accept|finish|clear|finish-parent`, `quest var {main}
  {index} {value}`, `quest global {id} {value}`, `quest rollback {id}`) are updated in step with
  the batch that changes each grammar, gaining `@s`. A GM UI older than the batch fails those
  actions against a newer server. Its check by command name (`allows("talent")`) keeps working
  through the per-command `allowed` (§2.7).
- `main` keeps every command working after every batch (§3).
- The tokenizer stays byte for byte (the CLI test), including its quoting.
- Node, `CustomOp`, the admin protos, the audit entry and GM talk change only additively; GM talk
  stays `v: 1`.
- Command names and aliases stay. Permission nodes change (subcommand nodes,
  `command.selector.many`), and stored grants follow through the migration data step (§2.7).
- Chat input is at most 80 characters (`CHAT_TEXT_MAX_CHARS`), so aliases matter there and
  completion does not apply.
- **Mixed regions** (closing wave). The compatibility target is the live release, whose games
  send no trees, beside this code; unreleased intermediate builds of `main` are not a target.
  Documented rolling-deploy limits:
  - `gcg hp <player> char <id> <hp> opponent` against an older multi, which ignores
    `GcgGmHp.lookup` and so changes the player's own copy of the character.
  - The new duration forms (`1h30m`) against an older target game, which cannot read them; the
    line is refused, not misread.
  - `tp <player> <player>` against an older target game, which reads `TeleportToPlayerOp` as no
    op and answers that the request does not run on that server; refused, not misread (§2.17).

## 5. Found along the way

- `testing.widget.ignore_cd` is never honoured: `seam/widget/mod.rs` passes
  `PermissionSet::empty()` to the widget code at both call sites. In scope (§2.7, phase S3).
- The target game re-checks no permission; only the frontend does. In scope (§2.5, phase S3).
- An `admin.run` line writes two audit rows. In scope (§2.16, phase C0).
- `console/INDEX.md` described `sceneplay battle <play_id> <1|2|3|4> [progress]`, but the code
  requires the number after `4`. Fixed by phase R in `commands/INDEX.md`.
- Node never lists stock commands (`node.proto:46`), so their trees need keeping for the admin
  API (§2.12).
- `combat.rs` cannot move to `open-shen-world-combat`: it imports `open-shen-world-gadget` and
  `open-shen-world-group`, which depend on world-combat (§2.1).
- The router writes an audit row for every routed call, the admin API's `RunOp` included
  (`crates/open-shen-transport/src/admin/router.rs:54-85`), so it stays the row writer (§2.16).
- `RunCommandReq` already carries the caller's `permissions` (field 2); the re-check takes its
  grants from there for `run` lines (§2.5).

## 6. Decisions (human, 2026-12-08)

Every open question was answered on 2026-12-08. These answers are binding and override anything
above that disagrees; the numbers are the old question numbers.

Scope and layout

- 1, 35: part 1 is the full migration, not a thin tree. Handlers move onto typed `Args` in part
  1; there is no stage where the tree and the old parsers coexist in a release.
- 25: a crate, `crates/open-shen-commands`, pure: the tree, primitive arg types, the parser,
  suggestions, usage, help, styled text, the flat wire form, the registry and the line path.
- 43: the dispatcher (send a parsed command through `AdminRouter`, run local and account calls,
  write audit rows, fan-out) is its own crate, `crates/open-shen-command-dispatch`, on top of
  `open-shen-commands` and `open-shen-transport`. `open-shen-commands` stays pure.
- `console/` in the game is the terminal frontend only. Chat goes to `chat/`, GM talk to
  `gm_talk/`, the op executor and admin subjects to `admin/`, definitions to `commands/`.
- Every crate holds its commands in a `commands/` module (`commands.rs` below three files).
- 38: registration through `Registrar::command` on the ECS plugin pipeline.
- 39: commands move to the crate their body lives in during part 1, with their migration.
- 40: stock op commands live in the game's `commands/`.
- 44: `[game.console]` keeps its name and keys.

Syntax (players type these too: Minecraft vocabulary, nothing shell-like)

- 20: no `--flags`, no `-x`. Former flags become positional optional chains, or named
  parameters (below). Quirks are replaced outright by the clean form.
- Named parameters (Grasscutter-style): trailing, after the positional arguments, any order.
  Each has a short prefix and a full name; `lv90`, `lv=90` and `level=90` all work and mix in
  one line. The bare prefix form applies only when the value starts with a digit. An unknown or
  repeated parameter is an error. Example: `spawn monster 21010101 x5 lv90 ah3`.
- 2: the target is a positional argument of type `player`, placed after the subcommand literals
  and before the values: `quest accept @s 35104`, `give @100000001 mora 10`. It may be omitted
  only when a remembered target exists (`target`); otherwise omitting it is an error, for players
  in chat too.
- `player` resolves a uid, `@s`, `@<uid>`, `@a` (region), `@w` (the world of the caller or the
  remembered target), and a unique online nickname, through node's online table. No offline
  nickname lookup; offline targets use the uid.
- 3: `@s`, `@<uid>`, `@a`, `@w`, nicknames and fan-out are all part 1 (8 in flight, per-request
  deadlines, folded replies).
- 19: literals match in any case; completion inserts lowercase.

Argument types

- 42: domain types go through a `Lookup` trait the game implements; the core never depends on
  `open-shen-resources`. The signature takes the target and the arguments parsed so far, so
  dependent lookups need no wire change later.
- Every indexable kind is part 1 (Appendix B): new pack name kinds for every named table a
  command takes (furniture, dungeon, activity, gallery, GCG card, daily task, home module,
  expedition path, chess map, ...), enum name lists for proto enums through the generator,
  code-name aliases (level tag, monster affix, server buff), and open state names added to the
  pack by hand.
- Ambiguous names are an error that lists the candidates with their ids and a telling field
  (rarity, code name, type). Hand-written aliases disambiguate common cases: `Traveler (male)`.
- World-state values (owned avatars, entities, loaded groups, running quests) are validated by
  the target game with a precise error in part 1; their completion is a later part.
- 17: Tab completion of a name inserts the quoted name.

Permissions

- 5, 37: each subcommand gets a required grant node (`command.quest.accept`); a broad grant with
  negatives denies specifics (`command.quest.*,-command.quest.clear`). The `covers` grant leak is
  fixed first.
- Stored grants are migrated once: an exact command node becomes its wildcard
  (`command.quest` -> `command.quest.*`) in accounts, admin tokens and configs.
- 4: multi-player selectors need their own grant node on top of the command's node and
  `.others`.
- 23: the target game re-checks the caller's permission on every routed command.
- 24: the `testing.widget.ignore_cd` bug is fixed in this refactor.

Output

- 6: formal register, no contractions, full sentences (§2.9).
- 7: plain output prefixes error lines with `Error: `.
- 8: Unity rich text renders in the Server contact chat (human, no check needed): chat gets
  colors in part 1.
- 9: Genshin-like palette, the same mapping in ANSI and rich text.
- 26: styled text is built with both builder methods and a format-like macro.
- 27: styled lines travel as a new field beside the plain strings.
- 28: counts get thousands separators, ids never.
- 29: wire offsets are UTF-8 bytes.
- 30: "did you mean" through `strsim`, top 3, for commands, subcommands and names.
- 32: `help <command>` shows permission nodes only to callers holding `*`.

Help and frontends

- 10: help is alphabetical.
- 11: terminal 15 commands a page. In chat each command is its own message, 8 commands a page,
  with a header and a footer message. GM talk unpaged.
- 34: chat pages by `help <page>`.
- 12, 36: `rustyline` 18.0.1.
- 13: Ctrl-C clears a non-empty line; on an empty line it starts the graceful shutdown.
- 14: history in memory only; no `history_file`.
- 33: the prompt shows the remembered target.
- 15: node carries each command's tree and summary in part 1.
- 16: GM talk changes additively on `v: 1` (`hello.tree`, `run.styled`), no `suggest` op.
- 18, 41: part 1 includes styled `OpReply` rendered by the CLI, `ListCommands` and
  `SuggestCommand` on the admin API from node's merged trees, and a completing CLI `shell`.
- 21: a generated `docs/wiki/COMMANDS.md`, kept current by a test, is part 1.
- 22: audit rows carry both the raw and the canonical line; the double `admin.run` row is fixed.

## 7. Questions the decisions leave open

Raised while rewriting the plan to §6; the body marks each working assumption.

- 45: With a remembered target, a typed target and a left-out one can read alike: in `give 202
  10`, `202` is a valid uid and a valid item. The same holds for a nickname that is also an item
  name. Options: try the left-out path first (working assumption), take only `@` forms as a typed
  target while a target is remembered, or try the typed path first.
- 46: The migration `command.quest` -> `command.quest.*` widens grants: an exact `command.quest`
  holds neither `command.quest.others` nor `command.quest.force` today (`contains`,
  `permission.rs:38`), and the wildcard holds both and the new `.many`. Recommendation: add a
  denial for each such node the holder did not hold, within the 64-node cap. Also,
  `command.give.*` does not hold `command.give`, which a command with no subcommands still
  requires; recommendation: rewrite only the nodes of commands that gained subcommand nodes.
- 47: Rollback past the migration locks holders out on older binaries. Keep the exact node beside
  the wildcard until a later cleanup, or rely on a backup restore?
- 48: `.others` and `.many`: one per command (`command.quest.others`, working assumption) or one
  per subcommand? Is `.many` the right name, or one global multi-player node?
- 49: Where the target game gets the caller's grants for the re-check: carried in `CallerInfo`
  (working assumption; guards version skew, trusts the frontend's copy) or read from the account
  on every routed command.
- 50: GM UI completion of the new lookup kinds (dungeon, activity, gallery, GCG cards, ...): GM
  talk has no `suggest` op and searches only items, avatars and quests. Add a list op per kind,
  inline small lists in `hello.tree`, or allow one `suggest` op after all?
- 51: `SuggestCommand` names: the admin service has no pack. Forward name suggestions to a game,
  load the name index in the admin service, or complete only literals, shapes and players?
- 52: Tab inserting a quoted name gives a line that fails when the name is shared by several ids
  (34 "Tenebrous Mimiflora"). Insert the id, with the name as the hint, when the name is not
  unique?
- 53: Former boolean flags (`--json`, `--hard`, `--force`) have no value, and named parameters
  always take one. Working assumption: they become optional trailing literals (`quest-report live
  json`), which are positional and ordered.

Settled by the orchestrator on 2026-12-08 so the work can proceed; the human may veto any:

- 45: with a remembered target, walk both readings. One parses: use it. Both parse: an error
  naming both readings, asking for `@<uid>` or `@s`. A bare number or nickname is a player only
  if the player resolver says it is a known player.
- 46: rewrite only the commands in the subcommand const (§2.7). An exact `command.x` becomes
  `command.x` (kept), `command.x.*`, and a denial of each extra node the holder did not hold
  before (`-command.x.others`, `-command.x.force`), never of a subcommand node. `-command.x`
  stays; `-command.x.*` becomes explicit denials of the extra nodes. An account that would pass
  the 64-node cap stays unchanged, logged at warn.
- 47: the exact node stays beside the wildcard, so a rollback keeps working.
- 48: `.others` stays one per command. Multi-player selectors need one global node,
  `command.selector.many`.
- 49: the caller's grants travel in `CallerInfo`.
- 50: GM talk gains one search op, `names { kind, prefix }`, over every lookup kind; still no
  `suggest` op.
- 51: the admin API forwards `SuggestCommand` to a game, which has the pack.
- 52: Tab inserts the quoted name when it is unique, else the id, with the name as the hint.
- 53: former yes/no flags become optional trailing literals (`quest-report live json`).
- 54 (human asked for full completion in `open-shen-tools`): phase G completes everything the
  server console completes: command and subcommand literals, players (`@s`, `@a`, `@w`, uids
  and online nicknames), every lookup kind through `names`, enum values, named parameter keys
  and values, usage hints and did-you-mean. World-state values stay in the later part on both
  sides, so the GM UI never offers less than the console.
- 55 (settled by the human, 2026-12-09): `open-shen-tools` depends on `open-shen-commands`, so
  the two licences meet. The GM UI and overlay ship as AGPL-3.0-only; no crate is relicensed.
- 56: the auto-agent commit hook requires its `Co-authored-by:` trailer. The user's own enforced
  hook wins over the no-attribution rule: its trailer is added to commits, and nothing else.

Orchestrator decisions of 2026-12-08, 2026-12-09 and 2026-12-10 during the migration; the human may veto any:

- Phase G: `open-shen-tools` depends on `open-shen-commands` by path (a git revision with a
  `[patch]` later), and a stable-toolchain check of `open-shen-commands` and `open-shen-types`
  joins the merge gate when G starts, since the GM UI pins stable.
- `quest fail|rollback|var|global` move onto the tree on `feat/gm-quest-book` itself, which
  merges only with the human's approval; no follow-up batch migrates them.
- `quest finish` takes no `force`: the old parser refused it, and only its usage string offered
  it (C1).
- The compatibility target of a mixed region is the live release plus this code; unreleased
  intermediate builds of `main` are not one (§4).
- On a tree hash mismatch the target re-parses the typed words with its own tree; the version
  sentence is added only when that parse fails (§2.5).
- A remote tree this build cannot read or refuses installs as a raw-word legacy row, routed by
  its sent hash, through one `CommandInfo::row_tree` for the dispatcher and the admin service
  (§2.12).
- `Duration` stays a wire argument type, a deviation from Appendix B.3; an older reader reads its
  unknown kind as `ArgType::Unknown`, which passes the rest of the line on (§2.3, §2.12).
- `time shift` reads its magnitude with the shared, strict duration parser (B.3).
- 2026-12-09: a `target` line is refused where the frontend keeps no target (a GM talk `run`
  without `console`, an admin `run`), and the dispatcher's errors there advise `@<uid>`; the
  parser's `MissingTarget` still names `target` (§2.6, §2.14).
- The combat and scene world commands are gated in the seam on exactly the plugins they need;
  `sceneplay` and `mpplay` need the feature-match plugin (§2.1).
- `gcg hp ... char` changes the player's own copy, the opponent's only when the player fields
  none; a defeated own copy is an error, and multi refuses an unknown lookup value (§2.4).
- A chat reply ends on the remembered target only when its line used it; GM talk's `run` reply
  carries the target as a field instead of a chat-style ending (§2.6).
- Declared permission nodes stay off the wire, and help lists them even when the declaring
  plugin's commands are hidden from the caller (§2.10).
- A ticked catalogue check whose quoted reply `main` no longer sends gets the new quote and is
  unticked; dated `FAIL` lines keep their dates and results, with the forms rewritten.
- C6 keeps the tree-less peer path for one release: legacy rows and raw words for a game that
  sends no tree, the typed-word fallback on the target and the hash-0 rule. It deletes the old
  parsers, `SpecKind::Custom`, the registry's custom table and the game's legacy definitions.

- The orchestrator's decision 3 (config strings rewritten on read) is superseded: admin tokens
  and `[sdk] default_permissions` are not rewritten on read, and their loaders log a warning for
  each exact node that reaches no subcommand. Stored accounts keep the one-time data migration
  (§2.7). This narrows the §6 line on admin tokens and configs, which the human may veto.
- `*` and `command.*` holders gain `command.selector.many` when phase T lands. This is intended:
  they already hold every command node.
- (2026-12-09) The game's `proto remap|clear|load` command takes the admin API's nodes as they
  are: `admin.proto.remap` for remap and clear, `admin.proto.schema` for load, each through a
  literal's `grant`, and `admin.proto` alone runs none. It has no `SPLIT_COMMANDS` entry, so no
  stored grant changes, and any frontend may run it for a holder of those nodes. A peer built
  before shared grants rejects a node-listed tree whose branches share one; accepted, since the
  stock `proto` is not node-listed.
- (2026-12-10) Positions and locations (§2.17):
  - (a) The three-word form is taken when the next three words all read as coordinates;
    otherwise one word is read as a player.
  - (b) The console, the CLI and the admin API have no position; a line with `~` from them is
    refused with a sentence telling them to type X Y Z.
  - (c) `~` resolves to absolute on the caller's own game, before any op leaves it.
  - (d) A location with `~` and a scene id is refused unless the scene is the caller's current
    one.
  - (e) The destination player must be online on the same game process as the moved player; the
    op carries the destination uid, and the target's game reads that player's scene and position.
    A destination other than the caller needs `.others` (human, 2026-12-10).
  - (f) A location's scene may only follow the three-word form; a fourth word after a player is
    refused.
  - (g, writer) A relative position takes the caller's scene, so it never lands at the caller's
    coordinates in the target's other scene. It may only move the caller or a player in the
    caller's world; anyone else is refused and pointed at `tp @<uid> @s`.
  - (h, writer) The caller's position is read only for a player's line holding a word that starts
    with `~`; a relative axis anywhere else in such a line costs one wasted world query.
  - (i) A teleport to a player travels as its own `AdminOp` variant, `TeleportToPlayerOp`, so a
    game older than it answers `WrongServer` during a rolling deploy instead of teleporting the
    target to (0, 0, 0).

Resolved:

- A holder could not grant a copy of their own set when it carried negatives, since
  `check_grant` checked one node at a time (`crates/open-shen-transport/src/admin/nodes.rs`).
  S2's guard checks the granted set as a whole with `covers`
  (`the_guard_passes_a_copy_of_the_holders_own_set`).

## Appendix A. Command index

`T` is the target rule (N none, P player, O online), `K` the kind. Files are under
`src/open-shen-game/src/` unless noted; `cmd` is `console/commands/mod.rs` (`commands/mod.rs` after
the move in phase R). Every node is `command.<name>` unless shown; builtins have none. A spec line
number points at its `CommandSpec {` line, one above `name:`.

### Always compiled

| Command | Aliases | T | K | Grammar | Spec / parser |
|---|---|---|---|---|---|
| `help` | `?` | N | Builtin | `[command]` | cmd:83 / `frontend/mod.rs:350` |
| `target` | `t` | N | Builtin | `<uid> \| off` | cmd:92 / `frontend/mod.rs:321` |
| `give` | `g` | P | Op | `<item:name> [count 1..=1e6, 1]` | cmd:101 / 2697 |
| `tp` | `teleport` | O | Op | `<x> <y> <z> [scene:name]` | cmd:110 / 2709 |
| `spawn` | | O | Op | `monster <id> [count 1..=50 [level 1..=200 [affix...]]] \| gadget <id> [count]`, `--ahead <0..=100>` | cmd:119 / 2726 |
| `prop` (`command.setprop`) | `setprop` | O | Op | `<prop name, PROP_ optional> <i64>` | cmd:129 / 2765 |
| `unlockmap` | | O | Op | none | cmd:138 / 2845 |
| `lockpoint` | | O | Custom | `<scene> <point>+` | cmd:147 / 1870 |
| `godmode` | `god` | O | Op | `on \| off` | cmd:156 / 2779 |
| `quest` | `q` | O | Op | `accept <quest> [--force] \| finish <quest> \| clear <main> \| finish-parent <main>` | cmd:165 / 2793 |
| `quest-report` (`command.questreport`) | `questreport` | N | Local | `--live [--json] [--main <id>]` | cmd:174 / 2961 |
| `questblock` | | O | Custom | `unlock \| normal` | cmd:183 / 815 |
| `talk` | | O | Custom | `finish <talk>` | cmd:192 / 843 |
| `heal` | `h` | O | Op | none | cmd:201 / 2841 |
| `killall` | `kill_all_monster` | O | Custom | `[all \| <group>] [force]` | cmd:210 / `combat.rs:36` |
| `mpblock` | | O | Custom | `<seconds>` | cmd:219 / `coop/leave.rs:146` |
| `energy` | | O | Custom | none | cmd:228 / `combat.rs:125` |
| `hp` | | O | Custom | `<percent 1..=100>` | cmd:237 / `combat.rs:146` |
| `kill` | | O | Custom | `self \| <entity> \| config <id> \| gadget <id>` | cmd:246 / `combat.rs:188` |
| `serverbuff` | | O | Custom | `add \| del <buff>` | cmd:255 / `combat.rs:379` |
| `kick` | | O | Op | none | cmd:264 / 2849 |
| `list` | `online` | N | Op | none | cmd:273 / 2853 |
| `announce` | | N | Op | `<seconds 1..=3600> <text 1..=500 chars>` | cmd:282 / 2858 |
| `mail` | | P | Op | `<title> <body> [item:count]{0..10}`, `--item-limit-type <n>` | cmd:291 / 2876 |
| `recharge` | | O | Op | `mcoin <id> \| card <id> \| battle-pass` | cmd:300 / 2821 |
| `time` | | N | Op | `set <rfc3339> \| shift <duration> \| reset` | cmd:309 / `time.rs:13` |
| `clock` | | O | Custom | `<H[:M]>` | cmd:318 / 1024 |
| `suite` | | O | Custom | `<group> <suite>` | cmd:327 / `scene.rs:40` |
| `dynamicgroup` | | O | Custom | `reg <group>` | cmd:336 / `scene.rs:59` |
| `group` | | O | Custom | `event <g> <EVENT> [p1 [p2 [p3 [source]]]] \| droptag <g> <config> <tag> [level] \| setvar <g> <name> <i64> \| reload <g> \| suite <g> <suite>` | cmd:345 / `scene.rs:120` |
| `worktop` | | O | Custom | `<config_id \| entity_id> <option>` | cmd:354 / `scene.rs:265` |
| `leveltag` | | O | Custom | `<id>` | cmd:363 / `scene.rs:328` |
| `dungeon` | | O | Custom | `<id>` | cmd:372 / `scene.rs:355` |
| `dungeonteam` | | O | Custom | `<id>` | cmd:381 / `scene.rs:368` |
| `randtask` | | O | Custom | `<id>` | cmd:390 / `scene.rs:383` |
| `dailytask` | | O | Custom | `set <id>+ \| claim \| resetvar [id]` | cmd:399 / 934 |
| `daily` | | O | Custom | `refresh` | cmd:408 / 1001 |
| `permission` (`admin.account.permissions`) | `perm` | N | Account | `set <account> <set> \| replace <from> <to>` | cmd:417 / 2912 |
| `openstate` | | O | Custom | `all \| reset \| <id> [value, 1]` | cmd:426 / 733 |
| `relog` | `reconnect` | O | Custom | none | cmd:435 / 767 |
| `chatban` | | O | Custom | `<seconds > 0> \| off` | cmd:444 / 785 |
| `avatar` | | O | Custom | `add <avatar:name en> \| level <avatar> <level>` | cmd:453 / 1062 |
| `talent` | | O | Custom | `unlock <avatar:name en> <0..=6>` | cmd:462 / 1145 |
| `team` | | O | Custom | `set <avatar id>+` | cmd:471 / 1189 |
| `weather` | | O | Custom | `clear \| <climate, CLIMATE_ optional> [forecasts]` | cmd:480 / 1813 |
| `train` | | O | Custom | `call` | cmd:519 / 873 |
| `abysswar` | | O | Custom | `start level \| region <id>` | cmd:528 / 892 |

### Feature-gated

| Command | Feature | K | Grammar | Spec / parser |
|---|---|---|---|---|
| `grouplink` | exploration | Custom | `register <bundle> <activity> \| unregister <bundle> [force] \| activate <b> \| finish <b> \| clear` | cmd:490 / 1230 |
| `areaexplore` | exploration | Custom | `<area> <points \| N%>` | cmd:500 / 1288 |
| `fishing` | exploration | Custom | `cast <bait> [fish entity]` | cmd:569 / `seam/exploration/fishing.rs:549` |
| `widget` | widget | Custom | `clearcd \| catch <monster> \| net <monster>` | cmd:510 / 1354 |
| `gcg` | gcg | Custom | `week <guest>+ \| level <n> \| deck <a,b,c> [card...] \| duel <level type> <level> [config] \| hp <card> <hp> \| dice <element>+ \| hand <card>` | cmd:538 / 1513 |
| `home` | home | Custom | `unlock_module <module> \| level <rank>` | cmd:548 / 1763 |
| `actdungeon` | activity | Custom | `effigy <challenge> <diff> [cond...] \| effigy2 <level> <diff> [skill] \| slab <index> <diff> [cond...] \| amusement <stage> \| chess <map> \| irodori <level> [--hard] [card...] \| fungus <dungeon> \| fungusplot <dungeon> <fungus>+` | cmd:559 / 1905 |
| `fungus` | activity | Custom | `capture <fungus> \| cultivate <id> <step>` | cmd:579 / 2077 |
| `expedition` | activity | Custom | `start <path> <avatar>+ \| recall <path> \| reward <path>` | cmd:589 / 2018 |
| `irodori` | activity | Custom | `flowerfinish <theme>` | cmd:599 / 2127 |
| `activity` | activity | Custom | `score <activity> <amount> \| setscorelimit <activity> <limit>` | cmd:609 / 2167 |
| `chess` | activity | Custom | `finishmap <map> \| clearmap \| level <n>` | cmd:619 / 2230 |
| `gacha` | gacha | Local (N) | `reload` | cmd:629 / 1321 |
| `rolecombat` | role-combat | Custom | `win \| reset` | cmd:639 / 2279 |
| `sceneplay` | world-play | Custom | `open <play> \| close <play> \| battle <play> 1 \| 2 \| 3 \| 4 <progress>` | cmd:649 / 2319 |
| `mpplay` | world-play | Custom | `open \| close \| match <play> \| clear` | cmd:659 / 2390 |
| `gallery` | world-play | Custom | `start \| stop <gallery>` | cmd:669 / 2463 |
| `hideandseek` | world-play + activity | Custom | `start <map> \| match <map> <match> \| endstage \| end` | cmd:679 / 2526 |
| `rankedmatch` | activity | Custom | `finish <gallery> <score>` | cmd:689 / 2603 |
| `fungustrain` | world-play + activity | Custom | `select <ids,...> [<ids,...>] \| backup <fungus> \| clear <dungeon>` | cmd:699 / `seam/activity/fungus_training.rs:408` |
| `vintage` | world-play + activity | Custom | `booth <entity> [p:c:slot...] \| hunt <stage>` | cmd:709 / `seam/activity/vintage.rs:82` |
| `wintercamp` | world-play + activity | Custom | `snowman <entity> [p:c:slot...]` | cmd:719 / `seam/activity/winter_camp.rs:25` |

Every feature-gated command targets an online player except `gacha`.

### Grammar quirks the tree must keep or replace

- `quest --force` is legal only on `accept`; elsewhere it is a trailing-argument error.
- `quest-report --main` is a bare flag that consumes the first free number (`--main --live 7`
  works).
- `killall ... force` and `grouplink unregister <id> force` take a bare trailing word.
- `openstate all|reset` and `fishing cast` compare their literals exactly, though both are
  `Custom`.
- `home` and `gallery` parse the id before checking the verb; `grouplink` checks world ownership
  before parsing.
- `sceneplay battle` uses `1`..`4` as literals, and only `4` takes a further number.
- `gcg hp <char_id|card_guid>` cannot tell its two forms apart; `worktop` decides by entity bits.
- `weather`'s usage lists seven climates, but any `ClimateType` but `NONE` parses.
- `avatar` and `talent` resolve English names only.

## Appendix B. Argument types

Every value a command takes that can resolve and complete. `excel/` is
`crates/open-shen-resources/src/excel/`, `cmd` is `console/commands/mod.rs` as in Appendix A, and
the counts are the 7.2 pack's. Resolution today: `ArgReader::id` (`console/args.rs:147`,
`commands/args.rs` after R) takes a decimal word as the id with no table check (`args.rs:154`)
and sends anything else to `NameIndex::lookup`
(`crates/open-shen-resources/src/index/names.rs:169`), exact then prefix, in one language;
several ids list five candidates (`args.rs:8`) and fail. The name index has six kinds
(`names.rs:12-22`); adding one is a pack `format_minor` bump.

### B.1 Part 1 keys

Static tables with names. "New" means a new pack name kind.

| Key | Source | Resolves by | Kind | Commands | Filters and detail |
|---|---|---|---|---|---|
| `item` | `ItemTables.materials` (`excel/item/mod.rs:16`), `.reliquaries` (`:632`), `.furniture` (`:696`), `WeaponTables.weapons` (`excel/item/weapon.rs:11`) | id, name | `ITEM` exists; furniture folded into `ITEM` (P1) | `give`, `mail` attachments, `fishing cast` bait | `material` (`MaterialType`), `weapon` (`WeaponType`), `artifact` (`EquipType`, set), `furniture`, `fish_bait` (`excel/gadget/fish.rs:145`); detail: rank |
| `avatar` | `AvatarTables.avatars` (`excel/avatar/mod.rs:15`) | id, name, hand aliases (`Traveler (male)`) | `AVATAR` exists | `avatar add\|level`, `talent unlock`, `team set`, `expedition start` | playable (`is_playable`, `excel/avatar/mod.rs:51`) |
| `monster` | `MonsterTables.monsters` (`excel/monster.rs:15`), names through `describes` (`monster.rs:118`) | id, name, code name `monster_name` (`monster.rs:18`) | `MONSTER` exists; code-name alias new | `spawn monster`, `widget catch\|net` | `monster_type` (`monster.rs:17`); detail: code name |
| `gadget` | `GadgetTables.gadgets` (`excel/gadget/mod.rs:12`) | id, code name (`jsonName`) | `GADGET` exists | `spawn gadget`, `kill gadget` | `gadget_type` (`gadget/mod.rs:14`); `spawn` hides `Bullet`, `Equip`, `MonsterEquip` |
| `scene` | `SceneTables.scenes` (`excel/scene.rs:11`) | id, name, hand aliases for the big worlds | `SCENE` exists | `tp`, `lockpoint` | `SceneType` (`crates/open-shen-types/src/codes/enums.rs:60`) |
| `quest`, `main_quest` | `QuestTables.mains`, `.subs` (`crates/open-shen-resources/src/quest.rs:95-97`) | id; a title resolves to its main, then to the first sub for `accept` (`args.rs:162-190`) | `QUEST` exists | `quest`, `quest-report main=` | |
| `dungeon` | `DungeonTables.dungeons` (`excel/dungeon/mod.rs:19`) | id, name | new `DUNGEON` | `dungeon`, `dungeonteam`, `actdungeon fungus\|fungusplot`, `fungustrain clear` | dungeon type; fungus dungeons for the fungus commands |
| `activity` | `ActivityTables.activities` (`excel/activity/mod.rs:444`) | id, name | new | `activity score\|setscorelimit`, `grouplink register` | |
| `gallery` | `DungeonTables.galleries` (`excel/dungeon/gallery.rs:11`) | id, name | new | `gallery start\|stop`, `rankedmatch finish` | `scene_id` (`gallery.rs:17`); galleries a ranked level names |
| `group_link` | `ExplorationTables.group_link_bundles` (`excel/exploration/group_link.rs:11`) | id, name | new | `grouplink` | |
| `daily_task` | `QuestTables.daily.tasks` (`excel/quest/daily_task.rs:12`) | id, title | new | `dailytask set\|resetvar` | `cityId` |
| `rand_task` | `QuestTables.rand_task.tasks` (`excel/quest/rand_task.rs:9`) | id, title | new | `randtask` | |
| `abyss_war_level` | `QuestTables.abyss_war_levels` (`excel/quest/abyss_war.rs:8`) | id, name | new | `abysswar start level` (`region` stays an `Int`) | |
| `home_module` | `HomeTables.modules` (`excel/home.rs:53`) | id, name | new | `home unlock_module` (`home level` is an `Int` over `HomeLevelRow`, `home.rs:74`) | |
| `expedition_path` | `ActivityTables.expedition_paths` (`excel/activity/mod.rs:854`) | id, name | new | `expedition` | |
| `gcg_char`, `gcg_card` | `GcgTables.characters` (`excel/gcg.rs:286`), `.cards` (`gcg.rs:311`) | id, name | new | `gcg deck`, `gcg hp`, `gcg hand` | |
| `gcg_level` | per-type level tables (`gcg.rs:1453-1457`), chosen by the level type literal | id; world levels by title | new for world levels | `gcg duel` | depends on the preceding literal |
| `explore_area` | `ExploreAreaTotalRow` (`excel/exploration/mod.rs:675`), names through `WorldAreaRow` (`excel/scene.rs:40`) | id, area name | new | `areaexplore` | |

Small activity tables, each a new kind:

| Key | Source | Name field | Commands |
|---|---|---|---|
| `effigy_challenge`, `effigy2_level`, `slab_dungeon` | `excel/activity/effigy.rs:108`, `:487`, `:574` | `titleTextMapHash`, `levelTitleTextMapHash` | `actdungeon effigy\|effigy2\|slab` |
| `amusement_stage` | `excel/activity/char_amusement.rs:38` | `stageNameTextMapHash` | `actdungeon amusement` |
| `chess_map` | `excel/activity/chess.rs:23` | `mapNameTextMapHash` | `actdungeon chess`, `chess finishmap` |
| `irodori_level`, `irodori_theme` | `excel/activity/irodori_chess.rs:171`, `excel/activity/mod.rs:1390` | none; `themeTitleTextMapHash` | `actdungeon irodori`, `irodori flowerfinish` |
| `fungus` | `excel/activity/fungus_fighter.rs:22` | `FungusNameExcelConfigData` | `fungus capture`, `fungusplot`, `fungustrain` |
| `mp_play` | `excel/dungeon/matching.rs:26` | `playNameTextMapHash` | `sceneplay`, `mpplay` |
| `hide_and_seek_map` | `excel/activity/hide_and_seek.rs:90` | `titleTextMapHash` | `hideandseek start\|match` |
| `vintage_hunt` | `ActivityTables.vintage_hunts` | quest title only | `vintage hunt` |
| `product_mcoin`, `product_card` | `excel/shop.rs:711`, `:741` | `itemNameTextMapHash` | `recharge mcoin\|card` |

Code names, resolved by the game's `Lookup` from fields already loaded, with no pack change:

| Key | Source | Code field | Commands |
|---|---|---|---|
| `level_tag` | `LevelTagRow` (`excel/scene.rs:161`) | `level_tag_name` (`scene.rs:167`, e.g. `2_4_Day`) | `leveltag` |
| `monster_affix` | `MonsterAffixRow` (`excel/monster.rs:145`) | `ability_name` (`monster.rs:147`) | `spawn monster` affixes |
| `server_buff` | `BuffRow` (`excel/item/mod.rs:556`) | ability or modifier name | `serverbuff add\|del` |

Choices over enums:

| Key | Source | Name list | Commands |
|---|---|---|---|
| `player_prop` | `PlayerProp` (`crates/open-shen-player-core/src/basic/props.rs:21`) | `ALL` (`props.rs:89`), `PROP_` optional | `prop` |
| `climate` | `ClimateType` (`crates/open-shen-world-scene/src/weather/mod.rs:30`) | `NAMES` (`weather/mod.rs:37`), `NONE` refused | `weather` |
| `event` | `EventType` (`crates/open-shen-world-group/src/consts.rs:12`) | `ALL` and `lua_name`, `EVENT_` to become optional | `group event` |
| `gcg_level_type` | proto `GCGLevelType` (`crates/open-shen-proto/v72/proto/cmd_gcg_common.proto:56`) | hand list today (`cmd:1655-1668`), generated in part 1 | `gcg duel` |
| `gcg_die` | proto `GCGDiceSideType` (`cmd_gcg_common.proto:139`) | hand list today (`cmd:1670-1685`, `omni` for `PAIMON`) | `gcg dice` |
| `item_limit_type` | proto `ItemLimitType` | generated | `mail limit=` |
| `open_state` | `OpenStateRow` (`excel/player.rs:22`) | `OPEN_STATE_*` names added to the pack by hand | `openstate` |

`ProductKind`, `QuestAction`, `AbyssWarMap` and on/off-style values stay literals. `ElementType`,
`WeaponType`, `EquipType`, `ItemType`, `MaterialType`, `SceneType` and `QualityType` serve only as
filters. Proto enums are emitted as `pub struct X(pub i32)` with a `name()` but no `ALL` or
`from_name` (`crates/open-shen-protobuf-compiler/src/emit/types.rs:235-262`); `code_enum!` has
`ALL` and an exact `from_excel_name` only (`crates/open-shen-types/src/macros.rs:50-84`). Phase P2
adds both.

Tables with no name stay an `Int` checked against the table: `talk` (`excel/quest/talk.rs:13`,
45,699 rows), `fungus_cultivate`, `gcg_guest` (`GcgWeekLevelRow`, `gcg.rs:1273`).

### B.2 World-state values

Validated by the target game with a precise error in part 1; completed in a later part. The
static ones complete in part 1 once their earlier argument is known, through `LookupCx.parsed`.

| Key | What | Where it lives | Commands |
|---|---|---|---|
| `owned_avatar` | avatars the target owns | `avatar::by_id` (`crates/open-shen-player-core/src/avatar/mod.rs:109`) | `avatar level`, `talent`, `team set`, `expedition start` |
| `entity` | an entity in the target's scene | `entity_by_id` (`crates/open-shen-world-scene/src/ids.rs:129`), `EntityCategory` (`crates/open-shen-types/src/ids/entity.rs:6`) | `kill`, `worktop`, `fishing cast`, `vintage booth`, `wintercamp snowman` |
| `group` | a scene group; loaded-ness is world state | `GroupScripts` (`src/open-shen-game/src/preset.rs:118`), `find_group` (`crates/open-shen-world-group/src/api.rs:33`) | `killall`, `suite`, `dynamicgroup`, `group` |
| `suite`, `group_var`, `config` | static once the group is known | `GroupScript` (`crates/open-shen-lua/src/config/group.rs:12-21`) | `suite`, `group suite\|setvar\|droptag`, `kill config`, `worktop` |
| `point` | static once the scene is known | `SceneTables.points` | `lockpoint` |
| `drop_tag` | a suggestion only, unchecked | `ChestDrops.by_tag` (`crates/open-shen-resources/src/server/drop/chest.rs:21`) | `group droptag` |
| `worktop_option` | an option of a worktop | the worktop entity | `worktop` |
| `running_quest`, `running_talk` | the target's quests and talks | `QuestBook` (`crates/open-shen-player-quest/src/state.rs:196`) | `quest finish\|finish-parent`, `talk finish` |
| `live_play`, `running_gallery` | the target's plays and galleries | `PlayRecords` (`crates/open-shen-feature-match/src/play/mod.rs:18`) | `sceneplay close\|battle`, `mpplay close`, `gallery stop` |
| `account`, `permission_set` | router-side; nodes from the registry | `PermissionSet` (`crates/open-shen-types/src/permission.rs:73`) | `permission set\|replace` |

### B.3 Structured shapes

Durations are the exception (closing wave, an accepted deviation): they are the wire type
`Duration` (§2.3, `CommandDurationArg`), read by one shared parser in `open-shen-commands` as bare
seconds (`90`) or `d`, `h`, `m`, `s` groups, descending, each once, any case, with no sign
(`1m30s`). `mpblock`, `chatban` and `announce` take it as is; `time shift` reads its magnitude
with the same parser after its own sign, replacing the scanner in `time.rs`.

Every other shape is a `Word` with a hint, parsed by its handler: an instant (`time set`, RFC
3339), a time of day (`clock <H[:M]>`), item tuples (`mail` attachments `<item>:<count>`), comma
lists (`gcg deck`, `fungustrain select`), node triples (`<parent>:<config>:<slot>` in `vintage
booth`, `wintercamp snowman`), an amount or percent (`areaexplore <points|N%>`), coordinates
(`tp`, three `Float`s), greedy text (`announce`) and quoted words (`mail <title> <body>`).

### B.4 Gaps

- Closed by P1 (pack format 2.25): furniture names are in the name index under `ITEM`, so
  `give <furniture name>` resolves. Before it the index had none and the GM UI listed furniture
  with blank names.
- Dungeon names are filed under their scene ids as `SCENE`, so `dungeon <name>` needs `DUNGEON`.
- Monster names are mostly ambiguous: 389 of 467 distinct English names fit more than one id
  ("Tenebrous Mimiflora" fits 34). Artifact piece names fit 27 to 30 ids, and scene 3 shares
  `BigWorld_LevelStreaming` with 257 other scenes. The detail column and the aliases are what
  make these usable.
- 1,871 of 3,518 monster rows have a display name; the rest resolve by id or, once added, by
  their `monster_name` code name.
- Gadget names are code names in every language.
- Open states have no names in the data or the protos. Since P1 the pack names them from the
  client's `OPEN_STATE_*` enum under the `OPEN_STATE` kind; 13 ids in 7200 to 7213, new in 7.2,
  have no name there and stay id-only.
- The fungus, irodori theme and vintage hunt name hashes have no text in any 7.2 text map; those
  keys resolve by id only.
- Proto enums have no name lists (`emit/types.rs:235-262`); phase P2 generates them.
- A new kind is dropped by an older reader (`names.rs:148-151`), so kinds ship with a pack, not
  with the server alone.
- The GM UI's `items` op matches substrings (`gm_talk.rs:759-826`) and `NameIndex` matches
  prefixes, so the GM UI and the console suggest different things for the same text until one
  rule wins.
- The 7.2 data spells the home module table `HomeworldModuleExcelConfigData`.

## Progress

- [12-08-2026] (18:05:39) Indexed every command (Appendix A), wrote the design, ran two adversarial
  reviews (facts, design) and applied both through a separate fixer: part 1 re-scoped to the thin
  tree. 37 questions banked; nothing implemented.
- [12-08-2026] (21:18:23) Moved the core into a new crate, `open-shen-commands` (human): §2.1
  gains the registration pipeline on `Registrar::command`, §2.3 the `Lookup` domain type, §2.14
  the admin side; question 25 answered, 38-42 banked.
- [12-08-2026] (21:19:45) Commands live in a `commands/` module of each crate; the game's stock
  commands move from `console/commands/` to `commands/` (human).
- [12-08-2026] (21:25:17) `console/` is the terminal only (human): §2.1 maps every file of today's
  `console/` to the crate or a game module, phase R does the split; questions 43-44 banked.
- [12-08-2026] (22:05:05) Rewrote the status, §2 to §5 and the phases to match the decisions in
  §6 (full migration in part 1, dispatch crate, named parameters, positional target, subcommand
  grants with a one-time migration, rich text in chat, node and admin API trees, the generated
  command page); added Appendix B (argument types) and banked questions 45-53 in §7.
- [12-08-2026] (22:27:32) Applied the plan review with the orchestrator's decisions: phase D
  replaced by C0 (`feat/command-dispatch-pipeline`), every command assigned to a batch, owners for
  the work in no phase, the reworked S1 and the migration data step, settled 45 and the
  `check_grant` note in §7; §2.1 records the shape phase R landed.
- [12-08-2026] (22:59:18) Merged R, P2, S1 and P1 (pack format 2.25: furniture under `ITEM`,
  `OPEN_STATE`, code-name aliases, hand-written aliases). Scenes 4 and 9 share a name; their
  aliases carry "(1.6)" and "(2.8)", inferred from area id order. Pack rebuild pending.
- [12-09-2026] (09:08:58) Waves 1 and 2 merged: R `7b385fa1a`, S1 `f7cb4cc62`, P2 `fd232045c`,
  P1 `43dca1d54`, A `5c57a42ce` with its review fixes `e485766f3`, S2 `b6ead9b33`, the
  `testing.widget.ignore_cd` fix `7e6cd4f4b`, node nicknames `b60865a0e`, H `f05bf9fde`, W2
  `3a0b38a7e`, the game's `Lookup` `0f14b6327` and C0 `e388dece1`. Settled 54 (full completion in
  `open-shen-tools`).
- [12-09-2026] (09:08:58) Wave 3 merged: W1 `0fc126acc`, W3 `b3255d257`, F `fb6c05db2`, T
  selectors `262f32a79`, C1 `23826443f`, W4 `a37170fa8`, K `fe67e5504`, S3 `d42435ce3`, C5
  `af27e6784`, C3 `bc02832fe`, C4 `ec610a5a5` and C2 `ad85b734c`, with a catalogue id fix
  `27a43b786`. Pack 2.25 is live. G is a branch in `open-shen-tools`, unmerged pending 55.
- [12-09-2026] (09:08:58) Closing wave: clean command forms in the catalogue `101acb95c`, command
  surfaces `2839c958c` (the chat target ending, declared nodes in help, audit lines in the admin
  API), command polish `85a543357` (`gcg hp` forms, router strings, bare-uid ambiguity tests) and
  remote trees `2ecef9e38` (other games' commands from their own trees, the typed-word re-parse,
  the shared `CommandInfo::row_tree`, the line's language). Plugin registration and the
  `duration` type, on `feat/game-plugin-command-registration`, are being merged. Synced §2.1 to
  §2.12, §3, §4, B.3, B.4 and §7 (55, 56 and the orchestrator's decisions).
- [12-09-2026] (12:16:37) Part 1 complete on `main`. Merged since the closing wave: plugin
  registration and the `duration` type `cdbebcdbb`, C6 (old parsers and the command spec registry removed, the
  tree-less peer path kept for one release) `ef9aff82f`, the reply voice pass `c3addedb7`, the
  last doc gaps `ea399bec9` and the last code gaps `984b35fbf` (suggestion-only lookup filters,
  per-call fan-out deadlines, the op node test). Two completeness sweeps found no missing phase or
  artifact. Open: G (branch in `open-shen-tools`, licence question 55 and the other session's
  commit), quest fail, rollback, var and global (another session's branch), every in-game check
  (recorded unticked; no client in this run).
- [12-10-2026] (02:35:26) Merged since: G on `open-shen-tools` main (`cd2d028`, console
  completion, styled replies, `unique` names), quest fail, rollback, var and global (`307e58215`),
  the gate stdin hand-off and the `proto` command with `NodeDef::grant` (`f3bb36070`), `target`
  refused where nothing remembers it (`d5fdacd09`), the point lookup reading a scene name
  (`c292343d1`) and the console editor on Windows (`e7f4bedbe`). A third completeness sweep found
  no missing phase, command or legacy path; `COMMANDS.md` is current. In-game rounds 1 to 5
  ticked about 86 checks. Open: in-game checks only (round 6 running; Windows-host, second-game and
  zh-CN client checks waiting or blocked).
- [12-10-2026] (13:13:11) `feat/quest-state-verbs` adds `tp <player> scene <scene>` (the scene's
  born point, `TeleportOp.born = 6`, leaving field 5 to `to_uid`). The `<location>` rewrite of `tp`
  keeps the `scene` literal beside it.
- [12-23-2026] (17:46:00) `feat/contributed-changes` adds three console forms. `give` takes the named
  `lv`, `asc` and `r` for a weapon and then builds a `GrantWeaponOp` (an op of its own, since a game
  older than it would give the item without the stats; the router asks for an update instead). It
  needs an online player, as an offline grant carries no stats. `artifact give <player> <artifact>
  <main_stat> [sub_stats...] [lv=]` and `avatar skill <player> <avatar> <normal> <elemental>
  <burst>` are player-core world commands, so they need no op. All three refuse what the game could
  not produce, all or nothing. New nodes: `command.artifact.give`, `command.avatar.skill`; `give`
  keeps `command.give`. Their text is in `command-give.ftl`, `command-artifact.ftl`,
  `command-avatar.ftl` and `admin.ftl`. Unit tests cover the rules (`item/exact.rs`,
  `avatar/skill/mod.rs`); the bag and talents pages are ACC-394 to ACC-396.
