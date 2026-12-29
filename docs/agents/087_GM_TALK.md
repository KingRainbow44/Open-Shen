# GM talk

You are implementing the server side of an in-game GM tool for Open Shen, a Rust game server.

The game client has unused built-in GM talk packets: `GmTalkReq { string msg }` (client -> server)
and `GmTalkRsp { string retmsg; string msg; int32 retcode }` (server -> client). A client-side mod
sends requests through `GmTalkReq` over the player's already-logged-in session and reads
`GmTalkRsp`. Make the game server answer them.

The contract is in open-shen-tools' `docs/protocol.md`; implement it exactly (JSON field names, op
names, error codes, shapes). If something in it is impossible or wrong for this codebase, make the
closest sane choice and say so precisely in your final report (field-level), because the client is
built against that document.

1. Base proto: `GmTalkReq` has no `(open_shen.command)` option, while `GmTalkRsp` has 783. Make
   `GmTalkReq` decodable by the gate for a 7.2 session and routable to the game like any other
   client request.
2. Game: a handler for `GmTalkReq` from a logged-in player, replying `GmTalkRsp` to that player.
   Plain-text `msg` (not starting with `{`) runs as one console line as the player; JSON `msg`
   runs the ops `hello`, `run`, `avatars`, `items` and `quests` per the doc. Long work must not
   block a world tick. Run the request only for the session's own uid; never trust a uid inside
   the JSON.
3. Tests per `testing.md`: JSON request parsing and dispatch, the plain-text path, a golden-ish
   encode of a response.
4. Docs: the feature in `docs/CATALOGUE.md` with its in-game checks left unticked.

---

# Agent

## Design

- Proto: base `GmTalkReq` becomes command 2351, the next unused base id (`schema.lock`). The v72
  crate already pairs it by name with 7.2's 5773 (`extra.proto`), so the gate decodes it and
  forwards it like any routed client packet; `GmTalkRsp` was already 783 <-> 28826.
- Game: `gm_talk.rs`, registered by login's plugin through `gm_talk::register`. The handler
  defers, then answers on `env.audits` (as chat does) and responds on the player's current world
  with the request's seq, dropping the answer when the login epoch changed.
  - Plain text: `Console::outcome` then `render`, the same as `Console::execute`, so `Ok` is
    "ran" (retcode 0) and any `AdminError` is "refused" (1).
  - JSON: `parse_request` (bad JSON, a wrong `v`, an unknown op or a bad field are `bad_request`
    with the id echoed when readable), `check` (`quests` needs `command.quest` or any of its
    subcommand nodes), `run_op`. Player state is read in one `world.run`; the item search runs on
    `spawn_blocking` first, then the page's owned counts are read in the world. `quests` copies
    the book, the random rows and the global vars off the world, then builds the list on
    `spawn_blocking`.
  - At most 4 requests per player are in flight; past that the request is answered at once with
    "busy: wait for the last answer" (retcode 1 for plain text, `internal` for JSON).
- Unit tests: parsing and dispatch errors, the quest permission gate, the reply encoding, the item
  search over a hand-built pack, the plain line against the stock commands. Everything sent to a
  real client is an in-game check (ACC-347).
- `quest_book` and `quest_main` both need `command.quest` or one of its subcommand nodes, as
  `holds_quest` reads `SPLIT_COMMANDS`. `quest_book` copies the book, the random rows and the
  global vars off the world as `quests` does, with the world's
  `Startabilities`, the memo the server's own accepts read. It builds on `spawn_blocking`, takes
  each main's verdict from that memo and renders reasons with the gate report's `describe`.
  `quest_main` copies only its main's parent, live steps and their random rows
  (`QuestBook::of_main`), plus the main's share config execs from `QuestScripts`, and builds on
  the async thread.
- Text hashes come from new row fields: `MainQuestRow` title and description, `SubQuestRow`
  description and step description, `ChapterRow` number and title hashes, icons and city, and
  `CityRow`'s name, which 7.2 writes under the scrambled `CCOHMABLMMK`.
- `quest fail <player> <step>`, `quest rollback <player> <main>`, `quest var <player> <main>
  <index> <value>` and `quest global <player> <id> <value>` are subcommands of the `quest` command
  tree (`commands/quest.rs`), each on its own node (`command.quest.fail`, `.rollback`, `.var`,
  `.global`, already in `SPLIT_COMMANDS`), and new `QuestAction`s on `QuestOp`, which gains
  `index` and `value`. Fail is player-quest's `force_fail` on a running step and, like finish,
  takes pack step ids; rollback is the new `restart_parent`, the body of the
  `ROLLBACK_PARENT_QUEST` exec, for a running main with a pack row (an ended one is refused,
  pointing at `quest clear`, since the rollback would drop its record), and its reply says when
  the first step no longer accepts and the main was dropped; the var setters call
  `write_quest_vars` and `set_global_var`, the writes the `SET_QUEST_VAR` and
  `SET_QUEST_GLOBAL_VAR` execs make, so the notify goes out and the conds reading the var recheck.
  Only `accept` takes `force`.
- Unit tests: the two ops' parsing and permission, `quest_book` and `quest_main` over a hand-built
  pack and book, the four subcommands on the tree and as `@s` lines through the console's dispatch
  on their own grants, and in the quest plugin's own world each subcommand against a step or var
  cond (fail, rollback from the first step, a quest var and a global var each accepting the step
  that waits on it).
- `subscribe` filters its topics (`quests` needs a quest node as `check` does, unknown ones
  dropped), then in the player's world, refused once the request's login epoch is no longer
  current, inserts or removes `QuestWatch`, a component holding a copy of the player's
  `QuestBook`. A `Login` player hook removes it, so a relog in the same world ends the
  subscription; a new login or a world change spawns a fresh entity without it.
- Events: one tick system (`Phase::Feature`) queries `(PlayerUid, Ref<QuestBook>, QuestWatch)`.
  With no subscriber it matches no entity and does nothing; no quest code path was touched. For a
  subscriber whose book changed since the system last ran (bevy change detection), it diffs the
  book against the copy: each main whose parent record (state, vars, recorded steps) or a live
  step (state, progress) differs, and each stored global var that differs. A non-empty diff
  replaces the copy and pushes one `GmTalkRsp` with no seq. Every write in a tick lands in that
  tick's one diff, so a burst coalesces into one event; a write made during the tick's own settle
  shows in the next tick.
- `quest_chain`: one pass over every step, talk and chapter of the pack turns their conds,
  contents and execs into edges, each end tagged with the main that owns it (a step's main, a
  talk's `questId`, a quest var's main) or none (global vars, chapters, talks of no main). That
  graph is built on `spawn_blocking` the first time a pack is asked and kept in a static with the
  chain check, swapped when the served pack's `Arc` changes.
  A breadth-first walk lists mains to `depth` and stubs one past it: a main's neighbours are the
  owners of its edges' other ends, and through a shared node the owners of the edges leaving it (a
  global var read leads to its writers, a write to its readers). Each `expand` id the walk left a
  stub is then listed too, in request order, its unseen neighbours becoming stubs; the walk doesn't
  go on from it. The reply keeps edges whose owned ends are all listed or stubs and that touch a
  listed main or a shared node a listed main touches; a stub's step is drawn as `main:<id>`. The
  world then copies the book, the random rows, the touched global vars, the finished flag of each
  listed talk and each listed main's share config execs, and the reply renders on `spawn_blocking`
  with the `quest_main` builder.
- `stalls` come from player-quest's `ChainCheck`, built once per pack and kept in that static, which
  walks each listed main from a fresh player in a sandbox world, about 8 ms a main in a debug
  build; the walk's tracing and metrics are muted. It is the static verdict on the chain, not the
  player's own progress. The walk is fixed per pack and main (fresh player, fixed seed), so each
  main's verdict is memoised next to the check, at most one entry per main of the pack; two
  requests racing on one main both walk it and store the same verdict.
- Unit tests: `subscribe` parsing and topic filtering, `quest_chain` parsing, clamp, permission
  and `expand` (two ids read, eight accepted, nine, a non-array or a non-integer entry a
  `bad_request`), the subscribe reply; the event system in a bare world (several writes in one tick
  give one event naming each main once, none for an unsubscribed or relogged player, none for a
  write that leaves the book as it was); `quest_chain` over a hand-built pack (every edge kind with
  its `via`, `state` and `negated`, the stub boundary at depths 0, 1 and 3, a stub step drawn as its
  main, `not_found`, the talk and stub JSON, the not-received and unique random var edges, a stub
  neither in the pack nor held left out, an expanded stub listed in full with its neighbours
  stubbed, an unreached or already listed expand changing nothing, expansions past the main cap
  dropped in request order), the stall reason format, and a second chain reusing the pack's cached
  graph and memoised stall verdicts.
- An ignored test writes the quest ops' replies for a fresh player on the real pack (`quest_book`,
  `quest_main`, `quest_chain` at depths 0, 1 and 3, `subscribe`, 355 at depth 1 expanding its first
  stub, then its first two, as `quest_chain_355_d1_x<a>` and `_x<a>_<b>`, and one `quests` event)
  into `GM_TALK_DUMP`, for the panel's wire test (`GM_WIRE_DIR` in gm-ui) to read.

## Where the server differs from `protocol.md`

- `avatars`: `element` and `weapon` are `"None"` for rows the pack gives no element or one of the
  five weapon types (the travelers' row depots, test rows).
- `items`: furniture `quality` is 0 (the furniture rows carry no rank). The id match is exact;
  the name match is a case-insensitive substring. An unnamed item's `name` is `""`.
- `quests`: `type` can also be `FQ` (festival). Each finish and fail entry carries an extra
  `count` (the content's target). `vars` holds all 40 quest vars. Steps of a finished parent come
  from its recorded child states, with empty `finish` and `fail`. `global_vars` lists every row
  of the pack's global var table with the player's value (its default when never written). Sub
  quest titles are `""`: the pack names main quests only.
- A JSON reply over 4 MiB is answered `internal`, and plain-text output past 4 MiB is cut with a
  `... (truncated)` line, since the tunnel kicks the player past 8 MiB.
- A fifth request in flight gets the busy answer above; the document has no busy code.
- `retmsg` is always empty, the plain-text path included.
- `hello` lists the game's local command registry only, not commands served by other processes.
- `run` `success` (and the plain-text retcode) is also false for a console timeout or internal
  error, not only a refusal. A player who left the world mid-request gets `internal`.
- `not_found` is sent only by `quest_main` and `quest_chain`. `[game.console] chat = false` does
  not turn GM talk off.
- `quest_main` also answers a held random main the pack has no row for; `not_found` is for a main
  neither in the pack nor held. A step with no row (a recorded random one) reads as a blank step:
  order and hashes 0, `accept` null, empty conds and execs. Step `finish_exec` includes the
  accept overlay's server-only finish execs, after the binout's own.
- `quest_book` `steps` and `quest_main` `steps` count the pack's steps plus any live or recorded
  step the pack lacks; for a pack main the two agree. A held random main has `title` `""`,
  `type` `""`, hashes, `chapter` and `series` 0, `startable` true and `blocked` empty: its rolled
  row stays on the world and the gate never holds a rolled main. `state` is `running` when the
  player holds live steps of a main without its parent record.
- `quest_book` chapter `level` is `needPlayerLevel`, not the pre-open in-activity level.
- `quest rollback` re-offers the main's own steps as the `ROLLBACK_PARENT_QUEST` exec does, for a
  running main only; `quest clear` also restarts an ended main and leaves the steps to the
  accept-by-cond pass.
- `quest fail` takes a step id or a running quest's title, as `quest finish` does. `quest global`
  refuses a key with no global var row. The var setters refuse a main the player never started.
- `subscribe`: `topics` is required; a missing list or a non-string entry is `bad_request`.
  Revoking every quest node mid-session ends an existing subscription at the next tick (the
  world's `Grants` copy). A co-op world change is a new login, so it ends the subscription too.
- Events: `quests` also fires for parent record changes the doc doesn't name (time vars, deduction
  words, check records, reward index). Chapter state changes alone send nothing. A change made
  during a tick's settle is pushed on the next tick, so an event can trail its change by one tick.
- `quest_chain` `depth` defaults to 0 when missing, `expand` to `[]`; `null` is a `bad_request`
  like any non-array. An `expand` id the walk didn't reach or already lists is ignored, and a
  repeated id expands once. A stub only an expansion reached is ignored too. `truncated` is true
  when a cap cut the reply: 32 listed mains (expansions included, the later ones dropped) and 128
  stubs in discovery order, 2048 talks by id, and 16384 edges by kind (`requires`, `writes`,
  `reads`, `progress`, `talk`, `rollback`, `chapter`), then by node. Edges naming a talk the talk
  cap dropped go too.
- `quest_chain` edges come from pack rows only: a held random main's rolled steps make none, and
  the main's share config execs make none. A `chapter` edge and a talk's `next` edge have no
  `via`. A `talk` edge from a talk begin cond on a step's state carries `state` and `negated`
  like `requires`. `QUEST_COND_STATE_INTERVAL` makes two edges: its first step wanting
  `running`, its second wanting `finished` with `negated` true. `QUEST_COND_QUEST_NOT_RECEIVE`
  makes one wanting `unstarted`. `QUEST_EXEC_UNIQUE_RANDOM_QUEST_VAR` writes each var in its
  `params[0]` list, though the server doesn't run that exec. Wanted step states use the
  `quests` names, so codes 0 and 1 both read `unstarted`; `QUEST_CONTENT_PARENT_QUEST_STATE_EQUAL`
  makes a `requires` edge from `main:<id>` wanting the parent state name (`running` for 0).
- `quest_chain` talks: `begin.conds` and `finish_exec` entries are `{ "type", "params" }` with
  string params, as in the talk table. A named talk the table lacks is listed blank (`main` 0,
  `LOGIC_NONE`, no conds, execs or next). `global_vars` lists only the global vars an edge names.
  A reached main neither in the pack nor held is left out of `mains` and `stubs`.
- `quest_chain` `stalls` are the chain check's offline verdict from a fresh player, at most one per
  listed main, never on a stub, and independent of the player's own progress.

## Progress

- [12-09-2026] (10:56:03) The GM talk replies are full sentences now; the design above still
  quotes the old texts.
  - Busy (plain text and JSON): "Too many requests are waiting for an answer. Wait for an answer,
    then send this request again."
  - `permission`: "You do not have the permission command.quest, which this request needs."
  - `bad_request`: "The request is not valid: <serde error>." for bad JSON, an unknown op, a bad
    field or an unknown `names` kind, and "The request uses protocol version <v>, but the game
    takes version 1. Use a panel built for protocol version 1." for a wrong `v`. The `names` kind's
    serde error is itself a sentence (`No lookup kind is called "<name>".`), so that reply ends in
    two periods.
  - `internal`: "The reply is <n> bytes, over the limit of 4,194,304 bytes. Narrow the request."
    for a JSON reply over 4 MiB; "The player is not in a world right now.", "The world stopped
    before the request finished." or "The request failed in the world." when the player's world
    could not be read; "The search failed on the server." for a failed item, quest or name search;
    "The game is not accepting requests right now." for `names` before the console is attached.
    The task error goes to the server log, never into the reply.
  - A plain-text line or `run` before the console is attached: "The game is not accepting
    commands right now. Wait until the game is running, then try again."
- [12-09-2026] (12:35:50) Each `names` row gains `unique` (additive, still `v: 1`): the name,
  inserted as completion inserts it (quoted where needed), resolves to this row alone in the
  request's language with the same kind, `args` and `target`, by the rule completion uses
  (`Candidate::reads_back`). A decimal name, one shaped like any command's named parameter, one
  shared with a row the kind leaves out, or one another language claims for another row, is
  false. Player rows follow the same rule against the online table (`OnlinePlayer::reads_back`;
  an `@` nickname is false too). A caller without `.others` is checked against the table as last
  fetched, never waiting on node, so their row is false before the first fetch. The panel
  inserts the quoted name when `unique`, else the id.
- [12-29-2026] (12:25:00) The server runs `QUEST_EXEC_UNIQUE_RANDOM_QUEST_VAR` now (QST-67). The `quest_chain` edges it
  makes stay as designed.
